//! Command-level round trips: a new project is edited only with engine commands, each edit is
//! checked, then the project is saved as .kfilm, reopened, and compared whole: the inspected
//! project and active sequence, every graphic clip's layers (`graphics.list`), the audio mixer,
//! and the program frame at several times. A second save of the reopened file must reopen the same.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

const SECOND: i64 = 254_016_000_000;
const FRAME: i64 = SECOND / 24;
const W: u32 = 64;
const H: u32 = 36;

fn run(doc: &mut FilmDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))
}

fn sequence(doc: &FilmDocument) -> Value {
    doc.inspect().unwrap()["sequence"].clone()
}

fn project() -> FilmDocument {
    let mut doc = FilmDocument::create("Edit.kfilm", W, H).unwrap();
    run(&mut doc, "sequence.new", json!({ "name": "Cut", "width": W, "height": H, "fps": 24, "video": 2, "audio": 2 }));
    let bars = run(&mut doc, "item.newBarsAndTone", json!({ "duration": 1016064000000_i64 }))["item"].clone();
    run(&mut doc, "timeline.place", json!({ "item": bars, "track": "V1", "time": 0 }));
    doc
}

fn clips(doc: &FilmDocument, kind: &str, track: usize) -> Vec<Value> {
    sequence(doc)[kind][track]["items"].as_array().unwrap().clone()
}

/// What a saved project keeps: the undo state, the unsaved flag, revision counters, the file the
/// session opened (none for a new project) and the timeline's selection belong to the open
/// session, not the project. So does the playhead here: a reopened project starts at 0 (recorded in the
/// features' `gap`).
fn lasting(doc: &mut FilmDocument) -> Value {
    let mut state = doc.inspect().unwrap();
    let graphics: Vec<Value> = state["sequence"]["video"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|track| track["items"].as_array().unwrap().clone())
        .filter_map(|item| item["clip"].as_i64())
        .filter_map(|clip| doc.execute("graphics.list", json!({ "clip": clip })).ok().map(|layers| json!({ "clip": clip, "layers": layers })))
        .collect();
    let mut mixer = doc.execute("mixer.inspect", json!({})).unwrap();
    // The mixer reads its strips' levels at the playhead (`at`), which is not saved.
    for strip in mixer["strips"].as_array_mut().into_iter().flatten() {
        strip.as_object_mut().map(|strip| strip.remove("at"));
    }
    let object = state.as_object_mut().unwrap();
    // Session state, not the document: undo, the preferences' revision, and the editor's state.
    for key in ["canUndo", "canRedo", "prefsRevision", "stateDigest"] {
        object.remove(key);
    }
    for key in ["dirty", "revision", "epoch", "path"] {
        object["project"].as_object_mut().unwrap().remove(key);
    }
    object.remove("playhead");
    for key in ["selection", "playhead"] {
        object["sequence"].as_object_mut().unwrap().remove(key);
    }
    object.insert("graphics".into(), Value::Array(graphics));
    object.insert("mixer".into(), mixer);
    state
}

fn frames(doc: &mut FilmDocument) -> Vec<Vec<u8>> {
    [0, SECOND, 2 * SECOND + 6 * FRAME, 3 * SECOND]
        .iter()
        .map(|time| {
            run(doc, "playhead.set", json!({ "time": time }));
            doc.render(0.0, 0.0, 1.0, W, H).unwrap()
        })
        .collect()
}

/// Saves and reopens as a host does: the file, and the person's view state (the open sequence,
/// the tabs) the host keeps apart from it and gives back (Kit UI protocol 7n).
fn reopen(doc: &FilmDocument) -> FilmDocument {
    let mut reopened = FilmDocument::open("Edit.kfilm", &doc.save(None).unwrap()).unwrap();
    assert!(reopened.restore_view(&doc.view_state()), "the view state is put back");
    reopened
}

fn differences(path: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for key in x.keys().chain(y.keys().filter(|key| !x.contains_key(*key))) {
                differences(&format!("{path}/{key}"), x.get(key).unwrap_or(&Value::Null), y.get(key).unwrap_or(&Value::Null), out);
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (at, (x, y)) in x.iter().zip(y).enumerate() {
                differences(&format!("{path}/{at}"), x, y, out);
            }
        }
        _ if a != b => out.push(format!("{path}: {a} != {b}")),
        _ => {}
    }
}

fn assert_round_trip(doc: &mut FilmDocument) {
    let mut reopened = reopen(doc);
    let (before, after) = (lasting(doc), lasting(&mut reopened));
    let mut changed = Vec::new();
    differences("", &before, &after, &mut changed);
    assert!(changed.is_empty(), "the project after saving and reopening:\n{}", changed.join("\n"));
    assert!(frames(&mut reopened) == frames(doc), "the program frames after saving and reopening");
    let mut again = reopen(&reopened);
    assert_eq!(lasting(&mut again), before, "a second save of the reopened file");
}

#[test]
fn tracks_and_clips_survive_save_and_reopen() {
    let mut doc = project();
    let matte = run(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": "#CC3300"}, "duration": 508032000000_i64 }))["item"].clone();
    run(&mut doc, "timeline.place", json!({ "item": matte, "track": "V2", "time": 254016000000_i64 }));
    run(&mut doc, "timeline.setTrack", json!({ "track": "V2", "name": "Overlay", "locked": false }));
    run(&mut doc, "timeline.setTrack", json!({ "track": "A2", "muted": true, "name": "Spare" }));
    let bars = clips(&doc, "video", 0)[0]["clip"].clone();
    run(&mut doc, "timeline.razor", json!({ "track": "V1", "time": 2 * SECOND }));
    let first = clips(&doc, "video", 0)[0]["clip"].clone();
    assert_eq!(first, bars);
    run(&mut doc, "timeline.trim", json!({ "clip": first, "edge": "out", "delta": -6 * FRAME }));
    run(&mut doc, "clip.rename", json!({ "clip": first, "name": "Opening 中文 ✓" }));
    let overlay = clips(&doc, "video", 1)[0]["clip"].clone();
    run(&mut doc, "clip.speedDuration", json!({ "clips": [overlay], "speed": 0.5 }));
    let video = clips(&doc, "video", 0);
    assert_eq!(video.len(), 2);
    assert_eq!(video[0]["duration"], 42 * FRAME);
    assert_eq!(video[0]["name"], "Opening 中文 ✓");
    assert_eq!(clips(&doc, "video", 1)[0]["speed"], 0.5);
    assert_round_trip(&mut doc);
}

#[test]
fn markers_and_in_out_survive_save_and_reopen() {
    let mut doc = project();
    run(&mut doc, "marker.add", json!({ "time": SECOND, "name": "Beat", "comment": "drop 中文", "color": "forest", "duration": 12 * FRAME }));
    run(&mut doc, "marker.add", json!({ "time": 3 * SECOND, "name": "End" }));
    run(&mut doc, "marker.markIn", json!({ "time": 12 * FRAME }));
    run(&mut doc, "marker.markOut", json!({ "time": 3 * SECOND }));
    let cut = sequence(&doc);
    assert_eq!(cut["markers"].as_array().unwrap().len(), 2, "{cut}");
    assert!(!cut["markIn"].is_null() && !cut["markOut"].is_null(), "{cut}");
    assert_round_trip(&mut doc);
}

/// A time is `kdm.Tick`, within ±2^53 ticks (about 9.85 hours): a command given a time beyond
/// that is refused, naming the parameter, and the project is unchanged.
#[test]
fn a_time_beyond_two_to_the_53_ticks_is_refused() {
    const LONG: i64 = 50_000;
    const { assert!(LONG * SECOND > 1 << 53) };
    let mut doc = project();
    let before = sequence(&doc);
    let refused = doc.execute("marker.markOut", json!({ "time": LONG * SECOND })).unwrap_err().to_string();
    assert!(refused.contains("`time`"), "{refused}");
    let refused = doc.execute("marker.markOut", json!({ "time": { "seconds": LONG } })).unwrap_err().to_string();
    assert!(refused.contains("`time`"), "{refused}");
    assert_eq!(sequence(&doc), before);
    assert_round_trip(&mut doc);
}

#[test]
fn transitions_survive_save_and_reopen() {
    let mut doc = project();
    run(&mut doc, "timeline.razor", json!({ "track": "V1", "time": 2 * SECOND }));
    let first = clips(&doc, "video", 0)[0]["clip"].clone();
    run(&mut doc, "sequence.applyVideoTransition", json!({ "clip": first, "edge": "out", "effect": "crossDissolve", "duration": 12 * FRAME }));
    let audio = clips(&doc, "audio", 0)[0]["clip"].clone();
    run(&mut doc, "sequence.applyAudioTransition", json!({ "clip": audio, "effect": "constantPower", "duration": 12 * FRAME }));
    let cut = sequence(&doc);
    assert_eq!(cut["video"][0]["transitions"].as_array().unwrap().len(), 1, "{cut}");
    assert_eq!(cut["audio"][0]["transitions"].as_array().unwrap().len(), 1, "{cut}");
    assert_round_trip(&mut doc);
}

#[test]
fn titles_survive_save_and_reopen() {
    let mut doc = project();
    let title = run(
        &mut doc,
        "graphics.newText",
        json!({ "text": "Kition 中文 ✓", "time": 0, "duration": 762048000000_i64, "track": 1, "fontSize": 12, "position": [6, 20] }),
    );
    let clip = title["clip"].clone();
    run(&mut doc, "graphics.set", json!({ "clip": clip, "layer": 0, "props": { "fillColor": {"rgb": "#FFCC00"}, "scale": 0.8, "rotation": 5 } }));
    run(&mut doc, "graphics.setText", json!({ "clip": clip, "layer": 0, "text": "Kition 中文 ✓ two" }));
    let layers = run(&mut doc, "graphics.list", json!({ "clip": clip }));
    assert!(layers.to_string().contains("Kition 中文 ✓ two"), "{layers}");
    assert!(lasting(&mut doc)["graphics"].to_string().contains("Kition 中文 ✓ two"), "the title's layers are compared");
    let shown = frames(&mut doc);
    assert!(shown[0] != shown[3], "the title shows at 0 s and is gone at 3 s");
    assert_round_trip(&mut doc);
}

#[test]
fn effects_keyframes_and_masks_survive_save_and_reopen() {
    let mut doc = project();
    let clip = clips(&doc, "video", 0)[0]["clip"].clone();
    run(&mut doc, "effect.apply", json!({ "clips": [clip], "effect": "gaussianBlur" }));
    run(&mut doc, "effect.setParam", json!({ "clip": clip, "effect": "motion", "param": "scale", "value": 1.2 }));
    run(&mut doc, "effect.addKeyframe", json!({ "clip": clip, "effect": "opacity", "param": "opacity", "time": 0 }));
    run(&mut doc, "effect.setParam", json!({ "clip": clip, "effect": "opacity", "param": "opacity", "time": 2 * SECOND, "value": 0.4 }));
    run(&mut doc, "mask.add", json!({ "clip": clip, "shape": "ellipse", "center": [32, 18], "size": [30, 20] }));
    let effects = &clips(&doc, "video", 0)[0]["effects"];
    assert!(effects.to_string().contains("gaussianBlur"), "{effects}");
    assert_round_trip(&mut doc);
}

#[test]
fn audio_levels_survive_save_and_reopen() {
    let mut doc = project();
    let clip = clips(&doc, "audio", 0)[0]["clip"].clone();
    run(&mut doc, "clip.audioGain", json!({ "clips": [clip], "gain": -6.0, "mode": "set" }));
    run(&mut doc, "clipMixer.set", json!({ "clip": clip, "effect": "volume", "param": "level", "value": -3.0, "time": SECOND, "keyframe": true }));
    run(&mut doc, "timeline.setTrack", json!({ "track": "A1", "volume": -2.0, "pan": -0.3 }));
    run(&mut doc, "mixer.setStrip", json!({ "strip": "Mix", "volume": -1.5 }));
    assert_eq!(clips(&doc, "audio", 0)[0]["gain"], -6.0);
    assert_round_trip(&mut doc);
}

/// [`project`] with its bars cut at 1, 2 and 3 seconds: four one-second pieces on V1, each linked
/// to its sound on A1.
fn four_pieces() -> FilmDocument {
    let mut doc = project();
    for time in [SECOND, 2 * SECOND, 3 * SECOND] {
        run(&mut doc, "timeline.razor", json!({ "time": time }));
    }
    assert_eq!(clips(&doc, "video", 0).len(), 4);
    assert_eq!(clips(&doc, "audio", 0).len(), 4);
    doc
}

/// Clip `at` on V1 (`video`) or A1 (`audio`).
fn piece(doc: &FilmDocument, kind: &str, at: usize) -> Value {
    clips(doc, kind, 0)[at]["clip"].clone()
}

/// Start, duration and source In of clip `at` on V1 (`video`) or A1 (`audio`), in ticks.
fn timing(doc: &FilmDocument, kind: &str, at: usize) -> (i64, i64, i64) {
    let clip = &clips(doc, kind, 0)[at];
    (clip["start"].as_i64().unwrap(), clip["duration"].as_i64().unwrap(), clip["sourceIn"].as_i64().unwrap())
}

/// Clip `id` as the active sequence shows it, on any track.
fn find_clip(doc: &FilmDocument, id: &Value) -> Value {
    let sequence = sequence(doc);
    ["video", "audio"]
        .iter()
        .flat_map(|kind| sequence[*kind].as_array().unwrap().clone())
        .flat_map(|track| track["items"].as_array().unwrap().clone())
        .find(|clip| clip["clip"] == *id)
        .unwrap_or_else(|| panic!("no clip {id} in the sequence"))
}

fn select(doc: &mut FilmDocument, clips: Value, linked: bool) {
    run(doc, "timeline.select", json!({ "clips": clips, "linked": linked }));
}

fn playhead(doc: &mut FilmDocument, time: i64) {
    run(doc, "playhead.set", json!({ "time": time }));
}

fn new_matte(doc: &mut FilmDocument, rgb: &str) -> Value {
    run(doc, "item.newColorMatte", json!({ "color": { "rgb": rgb }, "duration": 4 * SECOND }))["item"].clone()
}

/// Item `item`'s entry at the top of the Project panel.
fn project_entry(doc: &FilmDocument, item: &Value) -> Value {
    doc.inspect().unwrap()["project"]["root"]["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["item"] == *item)
        .cloned()
        .unwrap_or_else(|| panic!("no item {item} in the Project panel"))
}

/// The sequence named `name`, if the project has one.
fn sequence_named(doc: &FilmDocument, name: &str) -> Option<Value> {
    doc.inspect().unwrap()["sequences"].as_array().unwrap().iter().find(|sequence| sequence["name"] == name).cloned()
}

/// The active sequence's markers without their ids.
fn markers(doc: &FilmDocument) -> Vec<Value> {
    sequence(doc)["markers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|marker| {
            let mut marker = marker.clone();
            marker.as_object_mut().unwrap().remove("id");
            marker
        })
        .collect()
}

/// The project as the saved file stores it, with what `inspect` leaves out: an item's
/// interpretation, timecode, metadata and subclip range, and a clip's group, field options,
/// Scale to Frame Size, source channels and multi-camera state.
fn stored(doc: &FilmDocument) -> Value {
    serde_json::to_value(kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project).unwrap()
}

/// Item `item` as the saved file stores it.
fn stored_item(doc: &FilmDocument, item: &Value) -> Value {
    stored(doc)["items"][item.as_u64().unwrap().to_string()].clone()
}

/// The sequence named `name` as the saved file stores it: the clips on each of its video and audio tracks.
fn stored_tracks(doc: &FilmDocument, name: &str) -> [Vec<Vec<Value>>; 2] {
    let items = stored(doc)["items"].clone();
    let kind = &items.as_object().unwrap().values().find(|item| item["name"] == name).unwrap_or_else(|| panic!("no sequence {name}"))["kind"];
    ["videoTracks", "audioTracks"]
        .map(|tracks| kind[tracks].as_array().unwrap().iter().map(|track| track["items"].as_array().unwrap().clone()).collect())
}

/// Clip `id` as the saved file stores it, in whichever sequence holds it.
fn stored_clip(doc: &FilmDocument, id: &Value) -> Value {
    clip_of(&stored(doc), id)
}

/// Clip `id` of a [`stored`] project.
fn clip_of(project: &Value, id: &Value) -> Value {
    project["items"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|item| [item["kind"]["videoTracks"].clone(), item["kind"]["audioTracks"].clone()])
        .flat_map(|tracks| tracks.as_array().cloned().unwrap_or_default())
        .flat_map(|track| track["items"].as_array().cloned().unwrap_or_default())
        .find(|clip| clip["id"] == *id)
        .unwrap_or_else(|| panic!("no clip {id} in the saved file"))
}

/// Asserts that `read` answers the same after saving and reopening: for reads, and for what
/// [`assert_round_trip`] does not compare.
fn assert_read_round_trip(doc: &mut FilmDocument, what: &str, read: impl Fn(&mut FilmDocument) -> Value) {
    let before = read(doc);
    let mut reopened = reopen(doc);
    assert_eq!(read(&mut reopened), before, "{what} after saving and reopening");
}

#[test]
fn timeline_clip_edits_survive_save_and_reopen() {
    let (s, f) = (SECOND, FRAME);

    // Place: a matte goes on V2 at 1 s.
    let mut doc = four_pieces();
    let matte = new_matte(&mut doc, "#3366CC");
    run(&mut doc, "timeline.place", json!({ "item": matte, "track": "V2", "time": s }));
    let overlay = &clips(&doc, "video", 1)[0];
    assert_eq!((overlay["item"].clone(), overlay["start"].clone(), overlay["duration"].clone()), (matte, json!(s), json!(4 * s)));
    assert_round_trip(&mut doc);

    // Move: the last piece goes up to V2 at the same time.
    let mut doc = four_pieces();
    let last = piece(&doc, "video", 3);
    run(&mut doc, "timeline.move", json!({ "moves": [{ "clip": last, "track": "V2", "time": 3 * s }] }));
    assert_eq!(clips(&doc, "video", 1)[0]["clip"], last);
    assert_eq!(clips(&doc, "video", 1)[0]["start"], 3 * s);
    assert_eq!(clips(&doc, "video", 0).len(), 3);
    assert_round_trip(&mut doc);

    // Roll: the edit between the first two pieces moves a quarter second later.
    let mut doc = four_pieces();
    let (first, second) = (piece(&doc, "video", 0), piece(&doc, "video", 1));
    run(&mut doc, "timeline.roll", json!({ "left": first, "right": second, "delta": 6 * f }));
    assert_eq!(timing(&doc, "video", 0), (0, s + 6 * f, 0));
    assert_eq!(timing(&doc, "video", 1), (s + 6 * f, s - 6 * f, s + 6 * f));
    assert_round_trip(&mut doc);

    // Slip: the second piece shows a quarter second later of its media, in place, with its sound.
    let mut doc = four_pieces();
    let second = piece(&doc, "video", 1);
    run(&mut doc, "timeline.slip", json!({ "clip": second, "delta": 6 * f }));
    assert_eq!(timing(&doc, "video", 1), (s, s, s + 6 * f));
    assert_eq!(timing(&doc, "audio", 1), (s, s, s + 6 * f));
    assert_round_trip(&mut doc);

    // Slide: the second piece moves a quarter second later between its neighbours.
    let mut doc = four_pieces();
    let second = piece(&doc, "video", 1);
    run(&mut doc, "timeline.slide", json!({ "clip": second, "delta": 6 * f }));
    assert_eq!(timing(&doc, "video", 0), (0, s + 6 * f, 0));
    assert_eq!(timing(&doc, "video", 1), (s + 6 * f, s, s));
    assert_eq!(timing(&doc, "video", 2), (2 * s + 6 * f, s - 6 * f, 2 * s + 6 * f));
    assert_round_trip(&mut doc);

    // Rate Stretch: the last piece's end comes half a second earlier, so it plays twice as fast.
    let mut doc = four_pieces();
    let last = piece(&doc, "video", 3);
    run(&mut doc, "timeline.rateStretch", json!({ "clip": last, "edge": "out", "delta": -12 * f }));
    assert_eq!(timing(&doc, "video", 3), (3 * s, 12 * f, 3 * s));
    assert_eq!(clips(&doc, "video", 0)[3]["speed"], 2.0);
    assert_eq!(sequence(&doc)["duration"], 3 * s + 12 * f);
    assert_round_trip(&mut doc);
}

#[test]
fn keyboard_nudges_slips_and_slides_survive_save_and_reopen() {
    let (s, f) = (SECOND, FRAME);
    let unmoved = (2 * s, s, 2 * s);
    // The first three pieces on V1 after each command on the second piece and its sound.
    for (command, expected) in [
        ("timeline.nudgeLeft", [(0, s - f, 0), (s - f, s, s), unmoved]),
        ("timeline.nudgeRight", [(0, s, 0), (s + f, s, s), (2 * s + f, s - f, 2 * s + f)]),
        ("timeline.nudgeLeft5", [(0, s - 5 * f, 0), (s - 5 * f, s, s), unmoved]),
        ("timeline.nudgeRight5", [(0, s, 0), (s + 5 * f, s, s), (2 * s + 5 * f, s - 5 * f, 2 * s + 5 * f)]),
        ("timeline.slipLeft", [(0, s, 0), (s, s, s + f), unmoved]),
        ("timeline.slipRight", [(0, s, 0), (s, s, s - f), unmoved]),
        ("timeline.slipLeft5", [(0, s, 0), (s, s, s + 5 * f), unmoved]),
        ("timeline.slipRight5", [(0, s, 0), (s, s, s - 5 * f), unmoved]),
        ("timeline.slideLeft", [(0, s - f, 0), (s - f, s, s), (2 * s - f, s + f, 2 * s - f)]),
        ("timeline.slideRight", [(0, s + f, 0), (s + f, s, s), (2 * s + f, s - f, 2 * s + f)]),
        ("timeline.slideLeft5", [(0, s - 5 * f, 0), (s - 5 * f, s, s), (2 * s - 5 * f, s + 5 * f, 2 * s - 5 * f)]),
        ("timeline.slideRight5", [(0, s + 5 * f, 0), (s + 5 * f, s, s), (2 * s + 5 * f, s - 5 * f, 2 * s + 5 * f)]),
    ] {
        let mut doc = four_pieces();
        let second = piece(&doc, "video", 1);
        select(&mut doc, json!([second]), true);
        run(&mut doc, command, json!({}));
        let pieces: Vec<(i64, i64, i64)> = (0..3).map(|at| timing(&doc, "video", at)).collect();
        assert_eq!(pieces, expected, "{command}");
        assert_eq!(timing(&doc, "audio", 1), expected[1], "{command}: the linked sound");
        assert_round_trip(&mut doc);
    }

    // Nudge Up and Down move the selected clip one track.
    let mut doc = four_pieces();
    let (second, sound) = (piece(&doc, "video", 1), piece(&doc, "audio", 1));
    select(&mut doc, json!([second]), false);
    run(&mut doc, "timeline.nudgeUp", json!({}));
    assert_eq!(clips(&doc, "video", 1)[0]["clip"], second);
    select(&mut doc, json!([sound]), false);
    run(&mut doc, "timeline.nudgeDown", json!({}));
    assert_eq!(clips(&doc, "audio", 1)[0]["clip"], sound);
    assert_eq!((clips(&doc, "video", 0).len(), clips(&doc, "audio", 0).len()), (3, 3));
    assert_round_trip(&mut doc);
}

#[test]
fn targeted_track_switches_survive_save_and_reopen() {
    let mut doc = project();
    run(&mut doc, "timeline.toggleMuteTargetedAudio", json!({}));
    run(&mut doc, "timeline.toggleSoloTargetedAudio", json!({}));
    run(&mut doc, "timeline.toggleOutputTargetedVideo", json!({}));
    let tracks = sequence(&doc);
    for track in 0..2 {
        assert_eq!((tracks["audio"][track]["muted"].clone(), tracks["audio"][track]["solo"].clone()), (json!(true), json!(true)), "A{}", track + 1);
        assert_eq!(tracks["video"][track]["enabled"], false, "V{}", track + 1);
    }
    assert_round_trip(&mut doc);
}

/// Selects the rolling edit point between the first two pieces.
fn roll_point(doc: &mut FilmDocument) {
    let first = piece(doc, "video", 0);
    run(doc, "trim.selectEditPoint", json!({ "clip": first, "edge": "out", "kind": "roll" }));
}

#[test]
fn trim_mode_edits_survive_save_and_reopen() {
    let (s, f) = (SECOND, FRAME);
    // Each command rolls the selected edit point by `delta`.
    for (command, params, at, delta) in [
        ("trim.backward", json!({}), None, -f),
        ("trim.forward", json!({}), None, f),
        ("trim.backwardMany", json!({}), None, -5 * f),
        ("trim.forwardMany", json!({}), None, 5 * f),
        ("trim.nudge", json!({ "frames": 3 }), None, 3 * f),
        ("trim.extendToPlayhead", json!({}), Some(s + 6 * f), 6 * f),
    ] {
        let mut doc = four_pieces();
        roll_point(&mut doc);
        if let Some(time) = at {
            playhead(&mut doc, time);
        }
        run(&mut doc, command, params);
        assert_eq!(timing(&doc, "video", 0), (0, s + delta, 0), "{command}");
        assert_eq!(timing(&doc, "video", 1), (s + delta, s - delta, s + delta), "{command}");
        assert_round_trip(&mut doc);
    }

    // Apply Default Transition to the selected edit point.
    let mut doc = four_pieces();
    let (first, second) = (piece(&doc, "video", 0), piece(&doc, "video", 1));
    roll_point(&mut doc);
    run(&mut doc, "trim.applyDefaultTransition", json!({}));
    let transitions = sequence(&doc)["video"][0]["transitions"].clone();
    assert_eq!(transitions.as_array().unwrap().len(), 1);
    assert_eq!(
        (transitions[0]["effect"].clone(), transitions[0]["from"].clone(), transitions[0]["to"].clone()),
        (json!("crossDissolve"), first, second)
    );
    assert_round_trip(&mut doc);

    // Dynamic trimming: the edit rolls as the clock runs and stays where it stops.
    let mut doc = four_pieces();
    roll_point(&mut doc);
    run(&mut doc, "trim.shuttle", json!({ "direction": "forward", "clock": 0 }));
    run(&mut doc, "trim.tick", json!({ "clock": 250 }));
    assert_eq!(timing(&doc, "video", 0), (0, s + 6 * f, 0));
    assert_eq!(run(&mut doc, "trim.shuttleStop", json!({ "clock": 500 }))["committed"], true);
    assert_eq!(timing(&doc, "video", 0), (0, s + 12 * f, 0));
    assert_eq!(timing(&doc, "video", 1), (s + 12 * f, s - 12 * f, s + 12 * f));
    assert_round_trip(&mut doc);

    // Cancelling a dynamic trim puts the edit back.
    let mut doc = four_pieces();
    roll_point(&mut doc);
    run(&mut doc, "trim.shuttle", json!({ "direction": "forward", "clock": 0 }));
    run(&mut doc, "trim.tick", json!({ "clock": 250 }));
    assert_eq!(timing(&doc, "video", 0), (0, s + 6 * f, 0));
    run(&mut doc, "trim.cancelDynamic", json!({}));
    assert_eq!((timing(&doc, "video", 0), timing(&doc, "video", 1)), ((0, s, 0), (s, s, s)));
    assert_round_trip(&mut doc);
}

#[test]
fn playhead_trims_survive_save_and_reopen() {
    let (s, f) = (SECOND, FRAME);
    // The first three pieces on V1 after each command with the playhead a quarter second into the second.
    for (command, expected) in [
        ("trim.ripplePrevious", [(0, s, 0), (s, s - 6 * f, s + 6 * f), (2 * s - 6 * f, s, 2 * s)]),
        ("trim.rippleNext", [(0, s, 0), (s, 6 * f, s), (s + 6 * f, s, 2 * s)]),
        ("trim.previous", [(0, s, 0), (s + 6 * f, s - 6 * f, s + 6 * f), (2 * s, s, 2 * s)]),
        ("trim.next", [(0, s, 0), (s, 6 * f, s), (2 * s, s, 2 * s)]),
        ("trim.extendPreviousEdit", [(0, s + 6 * f, 0), (s + 6 * f, s - 6 * f, s + 6 * f), (2 * s, s, 2 * s)]),
        ("trim.extendNextEdit", [(0, s, 0), (s, 6 * f, s), (s + 6 * f, s + 18 * f, s + 6 * f)]),
    ] {
        let mut doc = four_pieces();
        playhead(&mut doc, s + 6 * f);
        run(&mut doc, command, json!({}));
        let pieces: Vec<(i64, i64, i64)> = (0..3).map(|at| timing(&doc, "video", at)).collect();
        assert_eq!(pieces, expected, "{command}");
        assert_eq!(timing(&doc, "audio", 1), expected[1], "{command}: the sound");
        assert_round_trip(&mut doc);
    }
}

#[test]
fn clip_marks_and_split_edits_survive_save_and_reopen() {
    let (s, f) = (SECOND, FRAME);

    // Mark Clip: In and Out around the clip under the playhead.
    let mut doc = four_pieces();
    playhead(&mut doc, s + 6 * f);
    run(&mut doc, "marker.markClip", json!({}));
    assert_eq!((sequence(&doc)["markIn"].clone(), sequence(&doc)["markOut"].clone()), (json!(s), json!(2 * s - f)));
    assert_round_trip(&mut doc);

    // Mark Selection: In and Out around the selected clips.
    let mut doc = four_pieces();
    let (second, third) = (piece(&doc, "video", 1), piece(&doc, "video", 2));
    select(&mut doc, json!([second, third]), true);
    run(&mut doc, "marker.markSelection", json!({}));
    assert_eq!((sequence(&doc)["markIn"].clone(), sequence(&doc)["markOut"].clone()), (json!(s), json!(3 * s - f)));
    assert_round_trip(&mut doc);

    // Split edit marks: video and audio In and Out apart.
    let with_splits = || {
        let mut doc = four_pieces();
        run(&mut doc, "marker.markIn", json!({ "time": 12 * f }));
        run(&mut doc, "marker.markOut", json!({ "time": 3 * s }));
        run(&mut doc, "marker.markSplitVideoIn", json!({ "time": 12 * f }));
        run(&mut doc, "marker.markSplitVideoOut", json!({ "time": 2 * s }));
        run(&mut doc, "marker.markSplitAudioIn", json!({ "time": s }));
        run(&mut doc, "marker.markSplitAudioOut", json!({ "time": 3 * s }));
        doc
    };
    let mut doc = with_splits();
    let split = sequence(&doc)["split"].clone();
    assert_eq!(
        [&split["videoIn"], &split["videoOut"], &split["audioIn"], &split["audioOut"]],
        [&json!(12 * f), &json!(2 * s), &json!(s), &json!(3 * s)]
    );
    assert_round_trip(&mut doc);

    // Clear In clears the In and both split Ins, Clear Out the Outs, and Clear In and Out all of them.
    for (command, cleared, kept) in [
        ("marker.clearIn", vec!["markIn", "videoIn", "audioIn"], vec![("markOut", 3 * s), ("videoOut", 2 * s), ("audioOut", 3 * s)]),
        ("marker.clearOut", vec!["markOut", "videoOut", "audioOut"], vec![("markIn", 12 * f), ("videoIn", 12 * f), ("audioIn", s)]),
        ("marker.clearInOut", vec!["markIn", "videoIn", "audioIn", "markOut", "videoOut", "audioOut"], vec![]),
    ] {
        let mut doc = with_splits();
        run(&mut doc, command, json!({}));
        let shown = sequence(&doc);
        let mark = |key: &str| if key.starts_with("mark") { shown[key].clone() } else { shown["split"][key].clone() };
        for key in cleared {
            assert!(mark(key).is_null(), "{command} clears {key}");
        }
        for (key, time) in kept {
            assert_eq!(mark(key), time, "{command} keeps {key}");
        }
        assert_round_trip(&mut doc);
    }
}

#[test]
fn range_chapter_and_cue_markers_survive_save_and_reopen() {
    let (s, f) = (SECOND, FRAME);
    let mut doc = four_pieces();
    run(&mut doc, "marker.markIn", json!({ "time": 12 * f }));
    run(&mut doc, "marker.markOut", json!({ "time": 3 * s }));
    run(&mut doc, "marker.addRangeInOut", json!({ "name": "In to Out", "comment": "c", "color": "rose" }));
    let range = run(&mut doc, "marker.addRange", json!({ "time": s, "duration": 12 * f, "name": "Range", "comment": "range 中文", "color": "teal" }))
        ["marker"]
        .clone();
    run(&mut doc, "marker.addChapter", json!({ "time": 2 * s, "name": "Chapter One" }));
    run(&mut doc, "marker.addFlashCue", json!({ "time": 3 * s, "name": "Cue" }));
    run(
        &mut doc,
        "marker.edit",
        json!({ "marker": range, "time": s + 6 * f, "name": "Range edited", "comment": "moved 中文", "color": "mango", "duration": 6 * f }),
    );
    // Clear Current Marker removes the marker under the playhead.
    run(&mut doc, "marker.add", json!({ "time": 3 * s + 12 * f, "name": "Gone" }));
    playhead(&mut doc, 3 * s + 12 * f);
    run(&mut doc, "marker.clearCurrent", json!({}));
    let marker = |start: i64, duration: i64, kind: &str, name: &str, comment: &str, color: &str| json!({ "start": start, "duration": duration, "kind": kind, "name": name, "comment": comment, "color": color });
    assert_eq!(
        markers(&doc),
        vec![
            marker(12 * f, 3 * s - 11 * f, "comment", "In to Out", "c", "rose"),
            marker(s + 6 * f, 6 * f, "comment", "Range edited", "moved 中文", "mango"),
            marker(2 * s, 0, "chapter", "Chapter One", "", "green"),
            marker(3 * s, 0, "flashCue", "Cue", "", "green"),
        ]
    );
    assert_round_trip(&mut doc);

    // Clear All Markers.
    let mut doc = four_pieces();
    run(&mut doc, "marker.add", json!({ "time": s, "name": "One" }));
    run(&mut doc, "marker.add", json!({ "time": 2 * s, "name": "Two" }));
    run(&mut doc, "marker.clearAll", json!({}));
    assert!(markers(&doc).is_empty());
    assert_round_trip(&mut doc);
}

#[test]
fn clip_and_item_labels_survive_save_and_reopen() {
    let mut doc = project();
    for at in 1..16 {
        run(&mut doc, "timeline.razor", json!({ "time": at * 6 * FRAME }));
    }
    let video: Vec<Value> = clips(&doc, "video", 0).iter().map(|clip| clip["clip"].clone()).collect();
    assert_eq!(video.len(), 16);
    let colours = [
        "violet",
        "iris",
        "caribbean",
        "cerulean",
        "forest",
        "rose",
        "mango",
        "purple",
        "blue",
        "teal",
        "magenta",
        "tan",
        "green",
        "brown",
        "yellow",
    ];
    for (clip, colour) in video.iter().zip(colours) {
        select(&mut doc, json!([clip]), false);
        run(&mut doc, &format!("edit.label.{colour}"), json!({ "clips": [clip] }));
        assert_eq!(find_clip(&doc, clip)["label"], colour);
    }
    // Edit > Label with the colour named.
    select(&mut doc, json!([video[15]]), false);
    run(&mut doc, "edit.label", json!({ "label": "mango" }));
    assert_eq!(find_clip(&doc, &video[15])["label"], "mango");
    // Lavender is a new clip's label: the first sound goes rose, then lavender again.
    let sound = piece(&doc, "audio", 0);
    select(&mut doc, json!([sound]), false);
    run(&mut doc, "edit.label.rose", json!({ "clips": [sound] }));
    assert_eq!(find_clip(&doc, &sound)["label"], "rose");
    run(&mut doc, "edit.label.lavender", json!({ "clips": [sound] }));
    assert_eq!(find_clip(&doc, &sound)["label"], "lavender");
    // An item in the Project panel.
    let bars = clips(&doc, "video", 0)[0]["item"].clone();
    run(&mut doc, "project.select", json!({ "items": [bars] }));
    run(&mut doc, "edit.label.teal", json!({ "items": [bars] }));
    assert_eq!(project_entry(&doc, &bars)["label"], "teal");
    assert_round_trip(&mut doc);
}

#[test]
fn item_properties_and_subclips_survive_save_and_reopen() {
    let mut doc = project();
    let bars = clips(&doc, "video", 0)[0]["item"].clone();
    let matte = new_matte(&mut doc, "#3366CC");

    // Make Subclip, and Edit Subclip on a second one.
    run(&mut doc, "project.select", json!({ "items": [matte] }));
    let subclip = run(&mut doc, "clip.makeSubclip", json!({ "id": matte, "startFrame": 12, "endFrame": 36, "name": "Sub 中文" }))["item"].clone();
    assert_eq!(project_entry(&doc, &subclip)["name"], "Sub 中文");
    assert_eq!(stored_item(&doc, &subclip)["kind"]["range"], json!({ "start": 12 * FRAME, "duration": SECOND }));
    let edited = run(&mut doc, "clip.makeSubclip", json!({ "id": matte, "startFrame": 12, "endFrame": 36 }))["item"].clone();
    run(&mut doc, "project.select", json!({ "items": [edited] }));
    run(&mut doc, "clip.editSubclip", json!({ "id": edited, "startFrame": 6, "endFrame": 30, "restrictTrims": false }));
    let kind = stored_item(&doc, &edited)["kind"].clone();
    assert_eq!((kind["range"].clone(), kind["restrictTrims"].clone()), (json!({ "start": 6 * FRAME, "duration": SECOND }), json!(false)));

    // Edit Offline on an offline file.
    let reel = run(&mut doc, "item.newOfflineFile", json!({ "name": "Reel", "fileName": "reel.mov", "duration": 2 * SECOND }))["item"].clone();
    run(&mut doc, "project.select", json!({ "items": [reel] }));
    run(
        &mut doc,
        "clip.editOffline",
        json!({ "id": reel, "mediaName": "Reel 2", "tapeName": "T2", "description": "d 中文", "scene": "4", "shot": "2", "logNote": "n" }),
    );
    let read = run(&mut doc, "metadata.get", json!({ "id": reel }));
    assert_eq!(read["name"], "Reel 2");
    for (field, value) in [("tapeName", "T2"), ("description", "d 中文"), ("scene", "4"), ("shot", "2"), ("logNote", "n")] {
        assert_eq!(read["metadata"][field], value, "{field}");
    }
    assert_read_round_trip(&mut doc, "the offline file's metadata", |doc| run(doc, "metadata.get", json!({ "id": reel })));

    // Breakout to Mono and Extract Audio make new items from the bars.
    run(&mut doc, "project.select", json!({ "items": [bars] }));
    let mono = run(&mut doc, "clip.breakoutToMono", json!({ "items": [bars] }))["items"].clone();
    assert_eq!(
        (project_entry(&doc, &mono[0])["name"].clone(), project_entry(&doc, &mono[1])["name"].clone()),
        (json!("Bars and Tone Left"), json!("Bars and Tone Right"))
    );
    let extracted = run(&mut doc, "clip.extractAudio", json!({ "items": [bars], "dir": "/extracted" }))["extracted"][0]["item"].clone();
    assert_eq!(project_entry(&doc, &extracted)["name"], "Bars and Tone Audio Extracted.wav");

    // The bars' audio channels, colour space, timecode, tape name and poster frame.
    run(&mut doc, "project.select", json!({ "items": [bars] }));
    run(&mut doc, "clip.audioChannels", json!({ "items": [bars], "format": "mono" }));
    run(&mut doc, "clip.interpretFootage", json!({ "items": [bars], "colorSpace": "slog3-sgamut3cine" }));
    run(&mut doc, "clip.setTimecode", json!({ "id": bars, "timecode": "01:00:00:00", "tapeName": "Tape 7" }));
    run(&mut doc, "clip.setPosterFrame", json!({ "id": bars, "time": SECOND }));
    let item = stored_item(&doc, &bars);
    assert_eq!(item["kind"]["interpret"]["audioChannels"], json!({ "clips": [[0], [1]], "format": "mono" }));
    assert_eq!(item["kind"]["interpret"]["colorSpace"], "sLog3SGamut3Cine");
    assert_eq!(item["kind"]["info"]["startTimecode"], 86400);
    assert_eq!(item["metadata"]["tapeName"], "Tape 7");
    assert_eq!(item["metadata"]["Poster Frame"], SECOND.to_string());

    // Clear Poster Frame on the matte leaves everything else as it was: the matte and its two subclips.
    run(&mut doc, "project.select", json!({ "items": [matte] }));
    let before = stored(&doc);
    for (part, start) in [(&subclip, 12 * FRAME), (&edited, 6 * FRAME)] {
        let kind = &before["items"][part.to_string()]["kind"];
        assert_eq!((kind["parent"].clone(), kind["range"]["start"].clone()), (matte.clone(), json!(start)));
    }
    run(&mut doc, "clip.setPosterFrame", json!({ "id": matte, "time": SECOND }));
    assert_eq!(stored_item(&doc, &matte)["metadata"]["Poster Frame"], SECOND.to_string());
    run(&mut doc, "clip.clearPosterFrame", json!({ "id": matte }));
    assert!(stored_item(&doc, &matte)["metadata"]["Poster Frame"].is_null());
    assert_eq!(stored(&doc), before, "clearing the poster frame changed something else");

    // Reads: Source Settings and Generate Audio Waveform answer the same after reopening.
    let source_settings = |doc: &mut FilmDocument| {
        run(doc, "project.select", json!({ "items": [bars] }));
        run(doc, "clip.sourceSettings", json!({ "id": bars }))
    };
    let waveform = |doc: &mut FilmDocument| {
        run(doc, "project.select", json!({ "items": [bars] }));
        run(doc, "clip.generateAudioWaveform", json!({ "items": [bars] }))
    };
    assert_eq!(source_settings(&mut doc)["codec"], "Synthetic");
    assert_eq!(waveform(&mut doc)["items"], json!([bars]));

    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
    assert_read_round_trip(&mut doc, "Source Settings", source_settings);
    assert_read_round_trip(&mut doc, "Generate Audio Waveform", waveform);
}

#[test]
fn clip_settings_and_volume_survive_save_and_reopen() {
    let mut doc = four_pieces();
    let video: Vec<Value> = (0..4).map(|at| piece(&doc, "video", at)).collect();
    let sound: Vec<Value> = (0..4).map(|at| piece(&doc, "audio", at)).collect();

    // Volume: a step on each sound, then a nudge.
    for (at, step, nudge, levels) in [
        (0, "clip.volumeUp", "clip.nudgeVolumeUp3", [1.0, 4.0]),
        (1, "clip.volumeDown", "clip.nudgeVolumeDown3", [-1.0, -4.0]),
        (2, "clip.volumeUpMany", "clip.nudgeVolumeDown1", [6.0, 5.0]),
        (3, "clip.volumeDownMany", "clip.nudgeVolumeUp1", [-6.0, -5.0]),
    ] {
        select(&mut doc, json!([sound[at]]), false);
        for (command, level) in [(step, levels[0]), (nudge, levels[1])] {
            run(&mut doc, command, json!({}));
            assert_eq!(clips(&doc, "audio", 0)[at]["effects"][0]["params"]["level"]["value"], level, "{command}");
        }
    }

    // Frame Hold Options on the first piece.
    select(&mut doc, json!([video[0]]), false);
    run(&mut doc, "clip.frameHoldOptions", json!({ "clips": [video[0]], "enabled": true, "holdOn": "in", "holdFilters": true }));
    assert_eq!(find_clip(&doc, &video[0])["frameHold"], json!({ "mediaTime": 0, "holdFilters": true }));

    // Field Options and Frame Blending on the second.
    select(&mut doc, json!([video[1]]), false);
    run(&mut doc, "clip.fieldOptions", json!({ "clips": [video[1]], "reverseFieldDominance": true, "processing": "alwaysDeinterlace" }));
    assert_eq!(stored_clip(&doc, &video[1])["fieldOptions"], json!({ "reverseFieldDominance": true, "processing": "alwaysDeinterlace" }));
    run(&mut doc, "clip.timeInterpolation.frameBlending", json!({ "clips": [video[1]] }));
    assert_eq!(find_clip(&doc, &video[1])["timeInterpolation"], "frameBlending");

    // Optical Flow through Set Time Interpolation, and Scale to Frame Size, on the third.
    select(&mut doc, json!([video[2]]), false);
    run(&mut doc, "clip.setTimeInterpolation", json!({ "clips": [video[2]], "mode": "opticalFlow" }));
    assert_eq!(find_clip(&doc, &video[2])["timeInterpolation"], "opticalFlow");
    run(&mut doc, "clip.scaleToFrameSize", json!({}));
    assert_eq!(stored_clip(&doc, &video[2])["scaleToFrame"], true);

    // Optical Flow, then Frame Sampling again, on the fourth.
    select(&mut doc, json!([video[3]]), false);
    run(&mut doc, "clip.timeInterpolation.opticalFlow", json!({ "clips": [video[3]] }));
    assert_eq!(find_clip(&doc, &video[3])["timeInterpolation"], "opticalFlow");
    run(&mut doc, "clip.timeInterpolation.frameSampling", json!({ "clips": [video[3]] }));
    assert_eq!(find_clip(&doc, &video[3])["timeInterpolation"], "frameSampling");

    // Audio Channels: the second sound takes its source's second channel only.
    select(&mut doc, json!([sound[1]]), false);
    run(&mut doc, "clip.audioChannels", json!({ "clips": [sound[1]], "channels": [1] }));
    assert_eq!(stored_clip(&doc, &sound[1])["sourceChannels"], json!([1]));

    // Link: the second piece and its sound come apart.
    select(&mut doc, json!([video[1], sound[1]]), false);
    run(&mut doc, "clip.link", json!({ "clips": [video[1], sound[1]] }));
    assert!(find_clip(&doc, &video[1])["link"].is_null() && find_clip(&doc, &sound[1])["link"].is_null());

    // Enable: the fourth piece and its sound are switched off.
    select(&mut doc, json!([video[3]]), true);
    run(&mut doc, "clip.enable", json!({}));
    assert_eq!((find_clip(&doc, &video[3])["enabled"].clone(), find_clip(&doc, &sound[3])["enabled"].clone()), (json!(false), json!(false)));

    // Group and Ungroup: the first and third are grouped and ungrouped; the second and fourth stay grouped.
    select(&mut doc, json!([video[0], video[2]]), false);
    run(&mut doc, "clip.group", json!({}));
    let group = stored_clip(&doc, &video[0])["group"].clone();
    assert!(group.is_u64(), "the first piece is grouped: {group}");
    assert_eq!(stored_clip(&doc, &video[2])["group"], group);
    run(&mut doc, "clip.ungroup", json!({}));
    assert!(stored_clip(&doc, &video[0])["group"].is_null() && stored_clip(&doc, &video[2])["group"].is_null());
    select(&mut doc, json!([video[1], video[3]]), false);
    run(&mut doc, "clip.group", json!({}));
    let group = stored_clip(&doc, &video[1])["group"].clone();
    assert!(group.is_u64(), "the second piece is grouped: {group}");
    assert_eq!(stored_clip(&doc, &video[3])["group"], group);

    // A read: Audio Peak answers the same after reopening.
    let peak = |doc: &mut FilmDocument| {
        select(doc, json!([sound[0]]), false);
        run(doc, "clip.audioPeak", json!({ "clips": [sound[0]] }))
    };
    assert!(peak(&mut doc)["peak"].is_number());

    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
    assert_read_round_trip(&mut doc, "Audio Peak", peak);
}

#[test]
fn frame_holds_and_fitting_survive_save_and_reopen() {
    let (s, f) = (SECOND, FRAME);
    let mut doc = four_pieces();
    let video: Vec<Value> = (0..4).map(|at| piece(&doc, "video", at)).collect();

    // Add Frame Hold in the second piece, and Insert Frame Hold Segment in the fourth.
    let held = run(&mut doc, "clip.frameHold", json!({ "clips": [video[1]], "time": s + 6 * f }))["clips"][0].clone();
    assert!(find_clip(&doc, &held)["frameHold"].is_object(), "Add Frame Hold: {}", find_clip(&doc, &held));
    let segment =
        run(&mut doc, "clip.insertFrameHoldSegment", json!({ "clip": video[3], "time": 3 * s + 6 * f, "duration": 12 * f }))["clip"].clone();
    let inserted = find_clip(&doc, &segment);
    assert_eq!((inserted["start"].clone(), inserted["duration"].clone()), (json!(3 * s + 6 * f), json!(12 * f)));
    assert!(inserted["frameHold"].is_object(), "Insert Frame Hold Segment: {inserted}");
    assert_eq!(sequence(&doc)["duration"], 4 * s + 12 * f);

    // Fit and Fill: in a 48 x 18 sequence the 64 x 36 bars fit at half size and fill at three quarters.
    run(&mut doc, "sequence.settings", json!({ "width": 48, "height": 18 }));
    select(&mut doc, json!([video[0]]), false);
    run(&mut doc, "clip.fitToFrame", json!({ "clips": [video[0]] }));
    assert_eq!(find_clip(&doc, &video[0])["effects"][0]["params"]["scale"]["value"], 0.5);
    select(&mut doc, json!([video[2]]), false);
    run(&mut doc, "clip.fillFrame", json!({ "clips": [video[2]] }));
    assert_eq!(find_clip(&doc, &video[2])["effects"][0]["params"]["scale"]["value"], 0.75);

    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
}

/// A multi-camera source sequence of the bars and a matte, placed on V2 and selected.
fn placed_multicam(doc: &mut FilmDocument) -> Value {
    let bars = clips(doc, "video", 0)[0]["item"].clone();
    let matte = new_matte(doc, "#33CC66");
    run(doc, "project.select", json!({ "items": [bars, matte] }));
    let source = run(doc, "clip.addMulticam", json!({ "items": [bars, matte], "method": "in", "name": "Cameras" }))["sequence"].clone();
    run(doc, "timeline.place", json!({ "item": source, "track": "V2", "time": 0 }));
    let placed = clips(doc, "video", 1)[0]["clip"].clone();
    select(doc, json!([placed]), false);
    placed
}

#[test]
fn nests_replacements_and_multicam_survive_save_and_reopen() {
    let s = SECOND;

    // Replace With Clip from the Source Monitor, with a matched frame, and from the bin; Nest; Automate to Sequence.
    let mut doc = four_pieces();
    let video: Vec<Value> = (0..4).map(|at| piece(&doc, "video", at)).collect();
    let from_source = new_matte(&mut doc, "#3366CC");
    run(&mut doc, "source.open", json!({ "id": from_source }));
    select(&mut doc, json!([video[1]]), false);
    run(&mut doc, "clip.replaceFromSource", json!({ "clips": [video[1]] }));
    assert_eq!((find_clip(&doc, &video[1])["item"].clone(), find_clip(&doc, &video[1])["sourceIn"].clone()), (from_source, json!(0)));
    let matched = new_matte(&mut doc, "#33CC66");
    run(&mut doc, "source.open", json!({ "id": matched }));
    select(&mut doc, json!([video[2]]), false);
    run(&mut doc, "clip.replaceFromSourceMatchFrame", json!({ "clips": [video[2]] }));
    assert_eq!((find_clip(&doc, &video[2])["item"].clone(), find_clip(&doc, &video[2])["sourceIn"].clone()), (matched, json!(2 * s)));
    let from_bin = new_matte(&mut doc, "#CC3366");
    run(&mut doc, "project.select", json!({ "items": [from_bin] }));
    select(&mut doc, json!([video[3]]), false);
    run(&mut doc, "clip.replaceFromBin", json!({ "clips": [video[3]], "item": from_bin }));
    assert_eq!(find_clip(&doc, &video[3])["item"], from_bin);
    select(&mut doc, json!([video[0]]), true);
    let nested = run(&mut doc, "clip.nest", json!({ "name": "Nested 中文" }));
    let nest = find_clip(&doc, &nested["clips"][0]);
    assert_eq!((nest["item"].clone(), nest["name"].clone()), (nested["sequence"].clone(), json!("Nested 中文")));
    let automated = new_matte(&mut doc, "#CCCC33");
    playhead(&mut doc, 4 * s);
    run(&mut doc, "project.select", json!({ "items": [automated] }));
    let placed = run(&mut doc, "clip.automateToSequence", json!({ "items": [automated], "method": "overwrite" }))["clips"][0].clone();
    let placed = find_clip(&doc, &placed);
    assert_eq!((placed["item"].clone(), placed["start"].clone()), (automated, json!(4 * s)));
    // The Source Monitor's clip belongs to the session, not the file: an unused matte opened there
    // is removed, which empties the Source Monitor.
    let unused = new_matte(&mut doc, "#999999");
    run(&mut doc, "source.open", json!({ "id": unused }));
    run(&mut doc, "edit.removeUnused", json!({}));
    assert!(doc.inspect().unwrap()["project"]["sourceItem"].is_null());
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));

    // Synchronize by In points, Merge Clips and Create Multi-Camera Source Sequence.
    let mut doc = four_pieces();
    let (bars, second) = (clips(&doc, "video", 0)[0]["item"].clone(), piece(&doc, "video", 1));
    let matte = new_matte(&mut doc, "#3366CC");
    run(&mut doc, "timeline.place", json!({ "item": matte, "track": "V2", "time": 2 * s, "sourceIn": s, "duration": s }));
    let overlay = clips(&doc, "video", 1)[0]["clip"].clone();
    select(&mut doc, json!([second, overlay]), false);
    run(&mut doc, "clip.synchronize", json!({ "method": "in" }));
    assert_eq!(find_clip(&doc, &overlay)["start"], s);
    run(&mut doc, "project.select", json!({ "items": [bars] }));
    let wav = run(&mut doc, "clip.extractAudio", json!({ "items": [bars], "dir": "/extracted" }))["extracted"][0]["item"].clone();
    run(&mut doc, "project.select", json!({ "items": [matte, wav] }));
    run(&mut doc, "clip.mergeClips", json!({ "items": [matte, wav], "method": "in", "name": "Merged" }));
    assert!(sequence_named(&doc, "Merged").is_some(), "Merge Clips makes a sequence");
    // the matte's picture over the extracted sound, from their In points, linked
    let [video, audio] = stored_tracks(&doc, "Merged");
    let placed = |tracks: &[Vec<Value>]| -> Vec<Vec<[Value; 4]>> {
        let clip = |clip: &Value| ["item", "start", "duration", "sourceIn"].map(|field| clip[field].clone());
        tracks.iter().map(|track| track.iter().map(clip).collect()).collect()
    };
    assert_eq!(placed(&video), [[[matte.clone(), json!(0), json!(4 * s), json!(0)]]]);
    assert_eq!(placed(&audio), [[[wav.clone(), json!(0), json!(4 * s), json!(0)]]]);
    assert!(video[0][0]["link"].is_number() && video[0][0]["link"] == audio[0][0]["link"], "the merged clips are linked");
    run(&mut doc, "project.select", json!({ "items": [bars, matte] }));
    run(&mut doc, "clip.addMulticam", json!({ "items": [bars, matte], "method": "in", "name": "Cameras" }));
    assert!(sequence_named(&doc, "Cameras").is_some(), "the multi-camera source sequence");
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));

    // Multi-Camera > Enable off on the placed source sequence.
    let mut doc = four_pieces();
    let placed = placed_multicam(&mut doc);
    run(&mut doc, "clip.multicamEnable", json!({ "enabled": false }));
    assert_eq!(stored_clip(&doc, &placed)["multicam"]["enabled"], false);
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));

    // Multi-Camera > Flatten puts the active camera's media in place of the source sequence.
    let mut doc = four_pieces();
    let bars = clips(&doc, "video", 0)[0]["item"].clone();
    let placed = placed_multicam(&mut doc);
    let on = |doc: &FilmDocument, kind: &str| -> Vec<Vec<[Value; 4]>> {
        let clip = |clip: &Value| ["item", "start", "duration", "sourceIn"].map(|field| clip[field].clone());
        (0..2).map(|track| clips(doc, kind, track).iter().map(clip).collect()).collect()
    };
    let source = find_clip(&doc, &placed)["item"].clone();
    let holds = |tracks: &[Vec<[Value; 4]>]| tracks.iter().flatten().filter(|clip| clip[0] == source).count();
    let (video, audio) = (on(&doc, "video"), on(&doc, "audio"));
    assert_eq!((holds(&video), holds(&audio)), (1, 1), "the source's picture and its sound are placed");
    assert_eq!(run(&mut doc, "clip.multicamFlatten", json!({}))["flattened"], 2);
    assert_eq!(clips(&doc, "video", 1)[0]["item"], bars);
    // the first camera's picture and sound at the same times, and every other clip as it was
    let flat = |tracks: Vec<Vec<[Value; 4]>>| -> Vec<Vec<[Value; 4]>> {
        let item = |[item, start, duration, source_in]: [Value; 4]| [if item == source { bars.clone() } else { item }, start, duration, source_in];
        tracks.into_iter().map(|track| track.into_iter().map(item).collect()).collect()
    };
    assert_eq!((on(&doc, "video"), on(&doc, "audio")), (flat(video), flat(audio)));
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
}

#[test]
fn music_remixes_survive_save_and_reopen() {
    let mut doc = FilmDocument::create("Edit.kfilm", W, H).unwrap();
    run(&mut doc, "sequence.new", json!({ "name": "Cut", "width": W, "height": H, "fps": 24, "video": 2, "audio": 2 }));
    // A Universal Counting Leader beeps every second: a steady beat to remix.
    let leader = run(&mut doc, "item.newCountingLeader", json!({ "duration": 30 * SECOND }))["item"].clone();
    run(&mut doc, "timeline.place", json!({ "item": leader, "track": "V1", "time": 0 }));
    run(&mut doc, "timeline.place", json!({ "item": leader, "track": "V2", "audioTrack": "A2", "time": 0 }));
    let (remixed, reverted) = (clips(&doc, "audio", 0)[0]["clip"].clone(), clips(&doc, "audio", 1)[0]["clip"].clone());

    // Enable Remix, then remix to 10 s through the properties and to 12 s.
    select(&mut doc, json!([remixed]), false);
    let enabled = run(&mut doc, "clip.remix.enable", json!({ "clip": remixed }));
    assert_eq!((enabled["remixed"].clone(), enabled["duration"].clone()), (json!(true), json!(30 * SECOND)));
    let shorter = run(&mut doc, "clip.remix.properties", json!({ "clip": remixed, "duration": 10 * SECOND }));
    assert_eq!((shorter["target"].clone(), find_clip(&doc, &remixed)["duration"].clone()), (json!(10 * SECOND), shorter["duration"].clone()));
    let remix = run(&mut doc, "clip.remix", json!({ "clip": remixed, "duration": 12 * SECOND }));
    assert_eq!((remix["target"].clone(), find_clip(&doc, &remixed)["duration"].clone()), (json!(12 * SECOND), remix["duration"].clone()));
    assert!(remix["pieces"].as_array().unwrap().len() > 1, "the remix cuts the music: {remix}");

    // Revert to Original on the second sound.
    select(&mut doc, json!([reverted]), false);
    run(&mut doc, "clip.remix.enable", json!({ "clip": reverted }));
    run(&mut doc, "clip.remix.properties", json!({ "clip": reverted, "duration": 10 * SECOND }));
    let original = run(&mut doc, "clip.remix.revert", json!({ "clip": reverted }));
    assert_eq!((original["remixed"].clone(), find_clip(&doc, &reverted)["duration"].clone()), (json!(false), json!(30 * SECOND)));

    // Remix properties without changes is a read; it answers for a remixed clip only.
    let report = |doc: &mut FilmDocument| {
        select(doc, json!([remixed]), false);
        run(doc, "clip.remix.properties", json!({ "clip": remixed }))
    };
    assert_eq!(report(&mut doc)["remixed"], true);
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
    assert_read_round_trip(&mut doc, "the remix", report);
}

/// The Source Monitor's clip belongs to the session, not the file: an unused matte opened there is
/// removed, which empties the Source Monitor (it also removes any other unused media).
fn empty_source_monitor(doc: &mut FilmDocument) {
    let unused = new_matte(doc, "#999999");
    run(doc, "source.open", json!({ "id": unused }));
    run(doc, "edit.removeUnused", json!({}));
    assert!(doc.inspect().unwrap()["project"]["sourceItem"].is_null());
}

/// Start, duration and source In of every clip on V1 (`video`) or A1 (`audio`).
fn timings(doc: &FilmDocument, kind: &str) -> Vec<(i64, i64, i64)> {
    (0..clips(doc, kind, 0).len()).map(|at| timing(doc, kind, at)).collect()
}

/// The names of the active sequence's video or audio tracks.
fn track_names(doc: &FilmDocument, kind: &str) -> Vec<Value> {
    sequence(doc)[kind].as_array().unwrap().iter().map(|track| track["name"].clone()).collect()
}

/// `read` with what belongs to the session left out: the playhead and the timeline's selection.
fn without_session(mut read: Value) -> Value {
    for key in ["playhead", "selection"] {
        read.as_object_mut().unwrap().remove(key);
    }
    read
}

#[test]
fn sequence_settings_tracks_and_mix_survive_save_and_reopen() {
    // Sequence Settings: name, frame size and rate, sample rate, mix, render quality and colour.
    let mut doc = project();
    run(
        &mut doc,
        "sequence.settings",
        json!({ "name": "Renamed 中文", "width": 48, "height": 18, "fps": 25, "sampleRate": 44100, "mix": "mono", "maxRenderQuality": true, "workingSpace": "rec2100Hlg", "wideGamut": true, "autoToneMap": true }),
    );
    let cut = sequence(&doc);
    assert_eq!(cut["name"], "Renamed 中文");
    let settings = &cut["settings"];
    assert_eq!(
        [&settings["width"], &settings["height"], &settings["frameRate"], &settings["sampleRate"], &settings["audioMaster"]],
        [&json!(48), &json!(18), &json!({ "numerator": 25, "denominator": 1 }), &json!(44100), &json!("mono")]
    );
    assert_eq!((settings["maxRenderQuality"].clone(), settings["preset"].clone()), (json!(true), json!("48x18 25")));
    assert_eq!(settings["color"], json!({ "working": "rec2100Hlg", "wideGamut": true, "autoToneMap": true }));
    assert_round_trip(&mut doc);

    // Drop-frame timecode, Color Management, Normalize Mix Track, and tracks added and deleted.
    let mut doc = project();
    run(&mut doc, "sequence.settings", json!({ "fps": 29.97, "dropFrame": true }));
    run(&mut doc, "sequence.colorSettings", json!({ "workingSpace": "rec2100Pq", "wideGamut": true, "autoToneMap": false }));
    let settings = sequence(&doc)["settings"].clone();
    assert_eq!((settings["frameRate"].clone(), settings["dropFrame"].clone()), (json!({ "numerator": 30000, "denominator": 1001 }), json!(true)));
    assert_eq!(settings["color"], json!({ "working": "rec2100Pq", "wideGamut": true, "autoToneMap": false }));
    let normalized = run(&mut doc, "sequence.normalizeMixTrack", json!({ "peak": -3.0 }));
    let gain = normalized["masterVolume"].as_f64().unwrap();
    assert!(gain > 0.0, "the bars' tone is raised: {normalized}");
    let mixer = run(&mut doc, "mixer.inspect", json!({}));
    let mix = mixer["strips"].as_array().unwrap().iter().find(|strip| strip["kind"] == "mix").unwrap();
    assert_eq!(mix["volume"].as_f64(), Some(gain));
    run(&mut doc, "sequence.addTracks", json!({ "video": 2, "audio": 2, "submix": 1, "audioType": "mono", "submixType": "stereo" }));
    assert_eq!(track_names(&doc, "video"), [json!("Video 1"), json!("Video 2"), json!("Video 3"), json!("Video 4")]);
    assert_eq!(track_names(&doc, "audio"), [json!("Audio 1"), json!("Audio 2"), json!("Audio 3"), json!("Audio 4")]);
    run(&mut doc, "sequence.deleteTracks", json!({ "audio": "A4" }));
    run(&mut doc, "sequence.deleteTrack", json!({ "track": "V4" }));
    assert_eq!(track_names(&doc, "video"), [json!("Video 1"), json!("Video 2"), json!("Video 3")]);
    assert_eq!(track_names(&doc, "audio"), [json!("Audio 1"), json!("Audio 2"), json!("Audio 3")]);
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
}

#[test]
fn sequence_edits_and_transition_settings_survive_save_and_reopen() {
    let (s, f) = (SECOND, FRAME);

    // Add Edit to All Tracks cuts the clips and the caption across the time; Join Through Edits
    // joins the clips again.
    let mut doc = project();
    run(&mut doc, "caption.add", json!({ "text": "Across", "time": 0, "duration": 2 * s }));
    assert_eq!(run(&mut doc, "sequence.addEditAllTracks", json!({ "time": s }))["cuts"], 3);
    assert_eq!((timings(&doc, "video"), timings(&doc, "audio")), (vec![(0, s, 0), (s, 3 * s, s)], vec![(0, s, 0), (s, 3 * s, s)]));
    let captions = caption_tracks(&mut doc)[0]["captions"].clone();
    assert_eq!(
        captions.as_array().unwrap().iter().map(|caption| (caption["start"].clone(), caption["duration"].clone())).collect::<Vec<_>>(),
        [(json!(0), json!(s)), (json!(s), json!(s))]
    );
    let through = |doc: &mut FilmDocument| run(doc, "sequence.throughEdits", json!({}));
    assert_eq!(through(&mut doc).as_array().unwrap().len(), 2);
    assert_read_round_trip(&mut doc, "List Through Edits", through);
    assert_eq!(run(&mut doc, "sequence.joinThroughEdits", json!({ "all": true }))["joined"], 2);
    assert_eq!((timings(&doc, "video"), timings(&doc, "audio")), (vec![(0, 4 * s, 0)], vec![(0, 4 * s, 0)]));
    assert_round_trip(&mut doc);

    // Lift the second piece, then Close Gap.
    let mut doc = four_pieces();
    run(&mut doc, "marker.markIn", json!({ "time": s }));
    run(&mut doc, "marker.markOut", json!({ "time": 2 * s - f }));
    run(&mut doc, "sequence.lift", json!({}));
    let lifted = vec![(0, s, 0), (2 * s, s, 2 * s), (3 * s, s, 3 * s)];
    assert_eq!(timings(&doc, "video"), lifted);
    assert_eq!(timings(&doc, "audio"), lifted);
    assert_round_trip(&mut doc);
    run(&mut doc, "sequence.closeGap", json!({ "track": "V1", "time": s + 12 * f }));
    let closed = vec![(0, s, 0), (s, s, 2 * s), (2 * s, s, 3 * s)];
    assert_eq!((timings(&doc, "video"), timings(&doc, "audio")), (closed.clone(), closed.clone()));
    assert_round_trip(&mut doc);

    // Extract the second piece. Reads: Inspect Sequence and the render bar answer the same.
    let mut doc = four_pieces();
    run(&mut doc, "marker.markIn", json!({ "time": s }));
    run(&mut doc, "marker.markOut", json!({ "time": 2 * s - f }));
    run(&mut doc, "sequence.extract", json!({}));
    assert_eq!((timings(&doc, "video"), timings(&doc, "audio")), (closed.clone(), closed));
    assert!(sequence(&doc)["markIn"].is_null());
    assert_eq!(sequence(&doc)["duration"], 3 * s);
    let inspected = |doc: &mut FilmDocument| without_session(run(doc, "sequence.inspect", json!({})));
    let bar = |doc: &mut FilmDocument| run(doc, "sequence.renderBar", json!({}));
    assert_eq!(inspected(&mut doc)["duration"], 3 * s);
    assert_eq!(bar(&mut doc)["segments"].as_array().unwrap().len(), 3);
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "Inspect Sequence", inspected);
    assert_read_round_trip(&mut doc, "the render bar", bar);

    // Edit Transition Settings on one cross dissolve; Clear Transition on another.
    let mut doc = four_pieces();
    let (first, second, third) = (piece(&doc, "video", 0), piece(&doc, "video", 1), piece(&doc, "video", 2));
    let kept = run(&mut doc, "sequence.applyVideoTransition", json!({ "clip": first, "edge": "out", "effect": "crossDissolve", "duration": 12 * f }))
        ["transition"]
        .clone();
    let cleared = run(
        &mut doc,
        "sequence.applyVideoTransition",
        json!({ "clip": third, "edge": "out", "effect": "crossDissolve", "duration": 12 * f }),
    )["transition"]
        .clone();
    run(&mut doc, "sequence.setTransition", json!({ "transition": kept, "duration": 6 * f, "align": "start", "reverse": true }));
    assert_eq!(run(&mut doc, "sequence.removeTransition", json!({ "transitions": [cleared] }))["removed"], 1);
    let transitions = sequence(&doc)["video"][0]["transitions"].clone();
    assert_eq!(
        transitions,
        json!([{ "id": kept, "effect": "crossDissolve", "start": s, "duration": 6 * f, "from": first, "to": second, "reverse": true, "align": "start", "params": {} }])
    );
    assert_round_trip(&mut doc);
}

#[test]
fn subsequences_and_simplified_copies_survive_save_and_reopen() {
    let s = SECOND;

    // Make Subsequence of the second and third pieces.
    let mut doc = four_pieces();
    let (second, third) = (piece(&doc, "video", 1), piece(&doc, "video", 2));
    select(&mut doc, json!([second, third]), true);
    let made = run(&mut doc, "sequence.makeSubsequence", json!({ "name": "Sub 中文" }));
    let sub = made["sequence"].clone();
    assert_eq!(made["name"], "Sub 中文");
    let kind = stored_item(&doc, &sub)["kind"].clone();
    for tracks in ["videoTracks", "audioTracks"] {
        let copies: Vec<(Value, Value, Value)> = kind[tracks][0]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|clip| (clip["start"].clone(), clip["duration"].clone(), clip["sourceIn"].clone()))
            .collect();
        assert_eq!(copies, [(json!(0), json!(s), json!(s)), (json!(s), json!(s), json!(2 * s))], "{tracks}");
    }
    // Make Subsequence loads the new sequence in the Source Monitor, which the file does not keep.
    assert_eq!(doc.inspect().unwrap()["project"]["sourceItem"], sub);
    empty_source_monitor(&mut doc);
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));

    // Simplify Sequence: a copy without the switched-off third piece, its empty tracks and the gap.
    let mut doc = four_pieces();
    let third = piece(&doc, "video", 2);
    select(&mut doc, json!([third]), true);
    run(&mut doc, "clip.enable", json!({}));
    let simplified =
        run(&mut doc, "sequence.simplify", json!({ "name": "Simple 中文", "removeDisabled": true, "removeEmptyTracks": true, "closeGaps": true }));
    assert_eq!(
        (simplified["removedClips"].clone(), simplified["removedTracks"].clone(), simplified["closedGaps"].clone()),
        (json!(2), json!(2), json!(s))
    );
    let copy = sequence(&doc);
    assert_eq!((copy["name"].clone(), copy["video"].as_array().unwrap().len()), (json!("Simple 中文"), 1));
    assert_eq!(timings(&doc, "video"), [(0, s, 0), (s, s, s), (2 * s, s, 3 * s)]);
    assert!(sequence_named(&doc, "Cut").is_some(), "the original stays");
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
}

/// Nine mattes as the cameras of a multi-camera source sequence, placed on V2 over the bars:
/// (the source sequence, the placed clip).
fn nine_cameras(doc: &mut FilmDocument) -> (Value, Value) {
    let colours = ["#CC0000", "#00CC00", "#0000CC", "#CCCC00", "#00CCCC", "#CC00CC", "#FFFFFF", "#808080", "#000000"];
    let items: Vec<Value> = colours.iter().map(|colour| new_matte(doc, colour)).collect();
    run(doc, "project.select", json!({ "items": items }));
    let source = run(doc, "clip.addMulticam", json!({ "items": items, "method": "in", "name": "Nine" }))["sequence"].clone();
    run(doc, "timeline.place", json!({ "item": source, "track": "V2", "time": 0 }));
    (source, clips(doc, "video", 1)[0]["clip"].clone())
}

/// Start, duration and multi-camera angle (as the saved file stores it) of every clip on V2.
fn angles(doc: &FilmDocument) -> Vec<(i64, i64, i64)> {
    let project = stored(doc);
    clips(doc, "video", 1)
        .iter()
        .map(|clip| {
            let angle = clip_of(&project, &clip["clip"])["multicam"]["angle"].as_i64().unwrap();
            (clip["start"].as_i64().unwrap(), clip["duration"].as_i64().unwrap(), angle)
        })
        .collect()
}

#[test]
fn multicam_camera_keys_survive_save_and_reopen() {
    let (s, f) = (SECOND, FRAME);
    let mut doc = project();
    nine_cameras(&mut doc);
    // Cut to Camera N at N quarter seconds: an edit there, and camera N from it.
    for n in 1..=9 {
        playhead(&mut doc, n * 6 * f);
        run(&mut doc, &format!("multicam.cutToCamera{n}"), json!({}));
    }
    let mut expected: Vec<(i64, i64, i64)> = vec![(0, 6 * f, 0)];
    expected.extend((1..9).map(|n| (n * 6 * f, 6 * f, n - 1)));
    expected.push((54 * f, 4 * s - 54 * f, 8));
    assert_eq!(angles(&doc), expected);
    assert_read_round_trip(&mut doc, "the cuts to the cameras", |doc| json!(angles(doc)));
    // Select Camera N switches the clip at the playhead: camera n on the cut after its own, and
    // camera 9 on the first, so that each of them changes the angle of its piece.
    for n in 1..=9 {
        let at = n % 9 + 1;
        playhead(&mut doc, at * 6 * f + 3 * f);
        run(&mut doc, &format!("multicam.selectCamera{n}"), json!({}));
        let piece = &mut expected[at as usize];
        assert_ne!(piece.2, n - 1, "camera {n} already shows there");
        piece.2 = n - 1;
        assert_eq!(angles(&doc), expected, "Select Camera {n}");
    }
    // Reads: Inspect Multi-Camera and the angle grid answer the same.
    let inspect = |doc: &mut FilmDocument| run(doc, "multicam.inspect", json!({ "time": 9 * f }));
    let grid = |doc: &mut FilmDocument| run(doc, "multicam.grid", json!({ "time": 9 * f }));
    assert_eq!(inspect(&mut doc)["angle"], 8);
    assert_eq!(grid(&mut doc)["cells"].as_array().unwrap().len(), 9);
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
    assert_read_round_trip(&mut doc, "Inspect Multi-Camera", inspect);
    assert_read_round_trip(&mut doc, "the angle grid", grid);
}

#[test]
fn multicam_switching_recording_and_cameras_survive_save_and_reopen() {
    let (s, f) = (SECOND, FRAME);

    // Switch the angle, record a pass of cuts, then cut while stopped.
    let mut doc = project();
    let (_, placed) = nine_cameras(&mut doc);
    assert_eq!(run(&mut doc, "multicam.switchAngle", json!({ "camera": 4, "clips": [placed] }))["angle"], 3);
    assert_eq!(angles(&doc), [(0, 4 * s, 3)]);
    run(&mut doc, "multicam.recordStart", json!({ "time": 0 }));
    run(&mut doc, "multicam.cut", json!({ "camera": 3, "time": s }));
    run(&mut doc, "multicam.cut", json!({ "camera": 5, "time": 2 * s }));
    assert_eq!(run(&mut doc, "multicam.recordStop", json!({ "time": 3 * s }))["cuts"], 2);
    assert_eq!(angles(&doc), [(0, s, 3), (s, s, 2), (2 * s, s, 4), (3 * s, s, 3)]);
    run(&mut doc, "multicam.cut", json!({ "camera": 2, "time": 3 * s + 6 * f }));
    assert_eq!(angles(&doc), [(0, s, 3), (s, s, 2), (2 * s, s, 4), (3 * s, s, 1)]);
    // Cut to Camera with its camera and time given: an edit there, and camera 6 from it.
    assert_eq!(run(&mut doc, "multicam.cutToCamera", json!({ "camera": 6, "time": 3 * s + 12 * f }))["angle"], 5);
    assert_eq!(angles(&doc), [(0, s, 3), (s, s, 2), (2 * s, s, 4), (3 * s, 12 * f, 1), (3 * s + 12 * f, s - 12 * f, 5)]);
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));

    // Edit Cameras: the second camera renamed and hidden, and every camera's audio.
    let mut doc = project();
    let (source, _) = nine_cameras(&mut doc);
    run(
        &mut doc,
        "multicam.editCameras",
        json!({ "sequence": source, "cameras": [{ "angle": 1, "name": "Wide 中文", "enabled": false }], "audio": "all" }),
    );
    let inspect = |doc: &mut FilmDocument| run(doc, "multicam.inspect", json!({ "time": 0 }));
    let cameras = inspect(&mut doc);
    assert_eq!(cameras["cameras"][1], json!({ "angle": 1, "name": "Wide 中文", "enabled": false, "video": true }));
    assert_eq!((cameras["audio"].clone(), cameras["shown"].clone()), (json!("all"), json!([0, 2, 3, 4, 5, 6, 7, 8])));
    assert_eq!(stored_item(&doc, &source)["kind"]["multicam"]["audio"], "allCameras");
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
    assert_read_round_trip(&mut doc, "Inspect Multi-Camera", inspect);
}

/// The active sequence's caption tracks as List Captions answers them, without the caption
/// selection (the session's).
fn caption_tracks(doc: &mut FilmDocument) -> Value {
    run(doc, "caption.list", json!({}))["tracks"].clone()
}

#[test]
fn caption_tracks_styles_and_captions_survive_save_and_reopen() {
    let (s, f) = (SECOND, FRAME);
    let mut doc = project();
    run(&mut doc, "caption.newTrack", json!({ "format": "subtitle", "name": "English 中文", "language": "en" }));
    run(&mut doc, "caption.newTrack", json!({ "format": "cea608", "name": "608", "language": "fr" }));
    run(&mut doc, "caption.newTrack", json!({ "format": "teletext", "name": "Gone" }));
    run(
        &mut doc,
        "caption.setTrack",
        json!({ "track": "C2", "name": "Français", "format": "cea708", "language": "fr-CA", "enabled": true, "locked": true, "syncLock": false }),
    );
    let style = json!({ "fontFamily": "Inter", "fontSize": 30.0, "color": { "rgb": "#FFCC00" }, "background": true, "backgroundColor": { "rgb": "#202020" }, "align": "left", "verticalAlign": "top", "lineSpacing": 1.5, "outline": 2.0, "outlineColor": { "rgb": "#000000" }, "highlightColor": { "rgb": "#33CCFF" }, "highlightScale": 1.5 });
    let mut params = style.clone();
    params["track"] = json!("C1");
    params["margin"] = json!(0.1);
    run(&mut doc, "caption.setStyle", params);

    // Captions on C1: added, split, merged, retexted with a speaker, retimed, trimmed, moved and deleted.
    let one = run(&mut doc, "caption.add", json!({ "track": "C1", "text": "One 中文", "time": 0, "duration": 2 * s }))["caption"].clone();
    let two = run(&mut doc, "caption.add", json!({ "track": "C1", "text": "Two", "time": 2 * s, "duration": s }))["caption"].clone();
    let three = run(&mut doc, "caption.add", json!({ "track": "C1", "text": "Three", "time": 3 * s, "duration": 12 * f }))["caption"].clone();
    let doomed =
        run(&mut doc, "caption.add", json!({ "track": "C1", "text": "Doomed", "time": 3 * s + 18 * f, "duration": 3 * f }))["caption"].clone();
    run(
        &mut doc,
        "caption.add",
        json!({ "track": "C3", "text": "Karaoke", "words": [{ "text": "sing", "start": 0, "end": 6 * f }, { "text": "along", "start": 12 * f, "end": s }] }),
    );
    let right = run(&mut doc, "caption.split", json!({ "caption": one, "time": s }))["captions"][0].clone();
    assert_eq!(run(&mut doc, "caption.merge", json!({ "captions": [two, three] }))["caption"], two);
    run(&mut doc, "caption.setText", json!({ "caption": one, "text": "Uno\nline two", "speaker": "Ann" }));
    run(&mut doc, "caption.setTimes", json!({ "caption": right, "start": s + 6 * f, "end": 2 * s - 6 * f }));
    assert_eq!(run(&mut doc, "caption.trim", json!({ "caption": one, "edge": "out", "delta": -6 * f }))["applied"], -6 * f);
    assert_eq!(run(&mut doc, "caption.delete", json!({ "captions": [doomed], "ripple": false }))["deleted"], 1);
    assert_eq!(run(&mut doc, "caption.move", json!({ "captions": [two], "delta": 6 * f }))["applied"], 6 * f);
    let shown = |tracks: &Value| -> Vec<(Value, Value, Value, Value)> {
        tracks["captions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|caption| (caption["start"].clone(), caption["end"].clone(), caption["text"].clone(), caption["speaker"].clone()))
            .collect()
    };
    let edited = vec![
        (json!(0), json!(18 * f), json!("Uno\nline two"), json!("Ann")),
        (json!(s + 6 * f), json!(2 * s - 6 * f), json!("One 中文"), Value::Null),
        (json!(2 * s + 6 * f), json!(3 * s + 18 * f), json!("Two\nThree"), Value::Null),
    ];
    assert_eq!(shown(&caption_tracks(&mut doc)[0]), edited);

    // Hide All, Show All, and Show Active Caption Tracks Only (C1).
    let enabled = |doc: &mut FilmDocument| -> Vec<Value> { caption_tracks(doc).as_array().unwrap().iter().map(|t| t["enabled"].clone()).collect() };
    run(&mut doc, "caption.hideAll", json!({}));
    assert_eq!(enabled(&mut doc), [json!(false), json!(false), json!(false)]);
    assert_read_round_trip(&mut doc, "the hidden caption tracks", |doc| json!(enabled(doc)));
    run(&mut doc, "caption.showAll", json!({}));
    assert_eq!(enabled(&mut doc), [json!(true), json!(true), json!(true)]);
    assert_read_round_trip(&mut doc, "the shown caption tracks", |doc| json!(enabled(doc)));
    assert_eq!(run(&mut doc, "caption.showActiveOnly", json!({ "track": "C1" }))["track"], caption_tracks(&mut doc)[0]["id"]);
    assert_eq!(enabled(&mut doc), [json!(true), json!(false), json!(false)]);

    // Delete Caption Track C3; export C1 as SubRip and import it as a new track.
    run(&mut doc, "caption.deleteTrack", json!({ "track": "C3" }));
    assert_eq!(run(&mut doc, "caption.export", json!({ "path": "/captions.srt", "track": "C1" }))["captions"], 3);
    let exported = doc.take_file("/captions.srt").unwrap();
    assert!(String::from_utf8_lossy(&exported).contains("00:00:02,250 --> 00:00:03,750\nTwo\nThree"));
    run(&mut doc, "caption.export", json!({ "path": "/captions.srt", "track": "C1" }));
    assert_eq!(run(&mut doc, "caption.import", json!({ "path": "/captions.srt", "name": "Imported" }))["captions"], 3);

    let tracks = caption_tracks(&mut doc);
    assert_eq!(tracks.as_array().unwrap().len(), 3);
    let c1 = &tracks[0];
    assert_eq!((c1["name"].clone(), c1["format"].clone(), c1["language"].clone()), (json!("English 中文"), json!("Subtitle"), json!("en")));
    for (key, value) in style.as_object().unwrap() {
        assert_eq!(&c1["style"][key], value, "style {key}");
    }
    assert!((c1["style"]["margin"].as_f64().unwrap() - 0.1).abs() < 1e-6);
    let c2 = &tracks[1];
    assert_eq!(
        [&c2["name"], &c2["format"], &c2["language"], &c2["locked"], &c2["syncLock"], &c2["enabled"]],
        [&json!("Français"), &json!("CEA-708"), &json!("fr-CA"), &json!(true), &json!(false), &json!(false)]
    );
    let imported = &tracks[2];
    let without_speakers: Vec<_> = edited.iter().map(|(start, end, text, _)| (start.clone(), end.clone(), text.clone(), Value::Null)).collect();
    assert_eq!((imported["name"].clone(), shown(imported)), (json!("Imported"), without_speakers));

    // Reads: List Captions and the exported file answer the same after reopening.
    let export = |doc: &mut FilmDocument| {
        run(doc, "caption.export", json!({ "path": "/again.srt", "track": "C1" }));
        Value::String(String::from_utf8(doc.take_file("/again.srt").unwrap()).unwrap())
    };
    assert_eq!(export(&mut doc), Value::String(String::from_utf8(exported).unwrap()));
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
    assert_read_round_trip(&mut doc, "List Captions", caption_tracks);
    assert_read_round_trip(&mut doc, "the exported captions", export);
}

/// [`project`] with a transcript of the bars' sound (in media time): "Hello um world." by Speaker 1,
/// a pause of 1.2 s, then "Second speaker here." by Speaker 2. Returns the document and the bars.
fn transcribed() -> (FilmDocument, Value) {
    let mut doc = project();
    let bars = clips(&doc, "video", 0)[0]["item"].clone();
    let at = |hundredths: i64| SECOND * hundredths / 100;
    let words: Vec<Value> =
        [("Hello", 25, 50, 0), ("um", 60, 90, 0), ("world.", 100, 140, 0), ("Second", 260, 300, 1), ("speaker", 300, 350, 1), ("here.", 350, 390, 1)]
            .iter()
            .map(|(text, start, end, speaker)| json!({ "text": text, "start": at(*start), "end": at(*end), "speaker": speaker }))
            .collect();
    let transcript = json!({ "language": "en", "speakers": [{ "name": "Speaker 1" }, { "name": "Speaker 2" }], "words": words });
    assert_eq!(run(&mut doc, "transcript.set", json!({ "id": bars, "transcript": transcript }))["words"], 6);
    (doc, bars)
}

/// The sequence transcript's words, as Inspect Transcript lists them.
fn transcript_words(doc: &mut FilmDocument) -> Vec<Value> {
    run(doc, "transcript.inspect", json!({}))["words"].as_array().unwrap().iter().map(|word| word["text"].clone()).collect()
}

#[test]
fn transcripts_and_speakers_survive_save_and_reopen() {
    let (mut doc, bars) = transcribed();
    // Rename Speaker by name, and by index in one item's transcript.
    run(&mut doc, "transcript.renameSpeaker", json!({ "speaker": "Speaker 2", "name": "Ann 中文" }));
    run(&mut doc, "transcript.renameSpeaker", json!({ "speaker": 0, "id": bars, "name": "Bo" }));
    assert_eq!(stored(&doc)["transcripts"][bars.to_string()]["speakers"], json!([{ "name": "Bo" }, { "name": "Ann 中文" }]));
    // Mark Selected Text sets In and Out around the last three words.
    let marked = run(&mut doc, "transcript.select", json!({ "from": 3, "to": 5 }));
    let cut = sequence(&doc);
    assert_eq!((cut["markIn"].clone(), cut["markOut"].as_i64().unwrap() + FRAME), (marked["start"].clone(), marked["end"].as_i64().unwrap()));
    // Create Captions from Transcript makes the first caption track.
    assert_eq!(
        run(&mut doc, "transcript.addCaptions", json!({ "maxChars": 12, "lines": 1, "name": "From transcript", "format": "subtitle" }))["captions"],
        5
    );
    let captions = sequence_named(&doc, "Cut").unwrap()["captionTracks"][0].clone();
    assert_eq!((captions["name"].clone(), captions["captions"].as_array().unwrap().len()), (json!("From transcript"), 5));

    // Reads: Inspect Transcript (with the playhead at 0: the current word is the session's),
    // Search Transcript and List Speech Models answer the same.
    let inspect = |doc: &mut FilmDocument| {
        playhead(doc, 0);
        run(doc, "transcript.inspect", json!({}))
    };
    let search = |doc: &mut FilmDocument| run(doc, "transcript.search", json!({ "query": "second spea" }));
    let models = |doc: &mut FilmDocument| run(doc, "transcript.models", json!({}));
    assert_eq!(inspect(&mut doc)["speakers"], json!(["Bo", "Ann 中文"]));
    assert_eq!(search(&mut doc)["matches"].as_array().unwrap().len(), 1);
    assert!(models(&mut doc)["models"].as_array().is_some_and(|models| !models.is_empty()));
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
    assert_read_round_trip(&mut doc, "Inspect Transcript", inspect);
    assert_read_round_trip(&mut doc, "Search Transcript", search);
    assert_read_round_trip(&mut doc, "List Speech Models", models);
}

#[test]
fn text_based_edits_survive_save_and_reopen() {
    let s = SECOND;
    let all: Vec<Value> = ["Hello", "um", "world.", "Second", "speaker", "here."].iter().map(|word| json!(word)).collect();
    let without_um: Vec<Value> = all.iter().filter(|word| *word != "um").cloned().collect();
    // "um" is spoken in frames 14 to 21.
    let (before, after) = (14 * FRAME, 22 * FRAME);
    let lifted = vec![(0, before, 0), (after, 4 * s - after, after)];
    let extracted = vec![(0, before, 0), (before, 4 * s - after, after)];
    // Each command on the transcribed bars: the words left, the sequence's duration, and the clips
    // of the picture and of the sound after it.
    for (command, params, words, duration, pieces) in [
        ("transcript.lift", json!({ "from": 1 }), without_um.clone(), 4 * s, Some(lifted)),
        ("transcript.extract", json!({ "from": 1, "to": 1 }), without_um.clone(), 4 * s - 8 * FRAME, Some(extracted.clone())),
        ("transcript.removeFillers", json!({}), without_um.clone(), 4 * s - 8 * FRAME, Some(extracted)),
        ("transcript.removePauses", json!({ "minPause": s, "keep": s / 10 }), all.clone(), 3 * s, None),
        ("transcript.delete", Value::Null, vec![], 4 * s, Some(vec![(0, 4 * s, 0)])),
    ] {
        let (mut doc, bars) = transcribed();
        let transcript = stored(&doc)["transcripts"][bars.to_string()].clone();
        assert_eq!(transcript["words"].as_array().unwrap().len(), 6);
        // Delete Transcript names the transcribed bars.
        let params = if params.is_null() { json!({ "items": [bars] }) } else { params };
        run(&mut doc, command, params);
        assert_eq!(transcript_words(&mut doc), words, "{command}");
        assert_eq!(sequence(&doc)["duration"], duration, "{command}");
        assert_eq!(timings(&doc, "video"), timings(&doc, "audio"), "{command}: the picture and its sound");
        if let Some(pieces) = pieces {
            assert_eq!(timings(&doc, "video"), pieces, "{command}");
        }
        assert!(["video", "audio"].iter().all(|kind| clips(&doc, kind, 0).iter().all(|clip| clip["item"] == bars)), "{command}");
        // The edits leave the transcript of the bars themselves whole; Delete Transcript takes it away.
        let left = stored(&doc)["transcripts"][bars.to_string()].clone();
        assert_eq!(left, if command == "transcript.delete" { Value::Null } else { transcript }, "{command}");
        assert_round_trip(&mut doc);
        assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
    }
}

#[test]
fn new_sequences_bins_and_generated_media_survive_save_and_reopen() {
    let s = SECOND;
    let mut doc = project();
    let first_bars = clips(&doc, "video", 0)[0]["item"].clone();
    // A new sequence with its own settings and tracks.
    let second =
        run(&mut doc, "sequence.new", json!({ "name": "Second 中文", "width": 48, "height": 18, "fps": 25, "sampleRate": 44100, "video": 1, "audio": 3, "mix": "mono", "trackType": "mono" }))
            ["sequence"]
            .clone();
    let active = sequence(&doc);
    assert_eq!((active["id"].clone(), active["name"].clone()), (second, json!("Second 中文")));
    let settings = &active["settings"];
    assert_eq!(
        [&settings["width"], &settings["height"], &settings["frameRate"], &settings["sampleRate"], &settings["audioMaster"]],
        [&json!(48), &json!(18), &json!({ "numerator": 25, "denominator": 1 }), &json!(44100), &json!("mono")]
    );
    assert_eq!((track_names(&doc, "video").len(), track_names(&doc, "audio").len()), (1, 3));

    // Generated media, an adjustment layer and an offline file, at the new sequence's size and rate.
    let mut made = Vec::new();
    for (command, params, name, kind) in [
        ("item.newBarsAndTone", json!({ "duration": 2 * s }), "Bars and Tone", "synthetic"),
        ("item.newBlackVideo", json!({ "duration": 2 * s }), "Black Video", "synthetic"),
        ("item.newColorMatte", json!({ "color": { "rgb": "#3366CC" }, "duration": 3 * s }), "Color Matte", "synthetic"),
        ("item.newCountingLeader", json!({ "duration": 11 * s }), "Universal Counting Leader", "synthetic"),
        ("item.newTransparentVideo", json!({ "duration": s }), "Transparent Video", "synthetic"),
        ("item.newAdjustmentLayer", json!({ "duration": 4 * s }), "Adjustment Layer", "adjustment"),
        (
            "item.newOfflineFile",
            json!({ "name": "Reel 中文", "fileName": "reel.mov", "tapeName": "T1", "video": true, "audio": true, "width": 1280, "height": 720, "fps": 25, "sampleRate": 48000, "channels": 1, "timecode": "01:00:00:00", "duration": 2 * s, "description": "d" }),
            "Reel 中文",
            "movie",
        ),
    ] {
        let item = run(&mut doc, command, params.clone())["item"].clone();
        let entry = project_entry(&doc, &item);
        assert_eq!(
            (entry["name"].clone(), entry["kind"].clone(), entry["duration"].clone()),
            (json!(name), json!(kind), params["duration"].clone()),
            "{command}"
        );
        made.push(item);
    }
    let [bars, black, matte, leader, clear, adjustment, offline] = <[Value; 7]>::try_from(made).unwrap();
    let generator = |doc: &FilmDocument, item: &Value| stored_item(doc, item)["kind"]["media"]["generator"].clone();
    assert_eq!(generator(&doc, &bars)["kind"], "barsAndTone");
    assert_eq!(generator(&doc, &black)["kind"], "blackVideo");
    assert_eq!(generator(&doc, &matte), json!({ "kind": "colorMatte", "color": { "rgb": "#3366CC" } }));
    assert_eq!(generator(&doc, &leader)["kind"], "countingLeader");
    assert_eq!(generator(&doc, &clear)["kind"], "transparentVideo");
    assert_eq!(stored_item(&doc, &bars)["kind"]["info"]["video"]["frameRate"], json!({ "numerator": 25, "denominator": 1 }));
    assert_eq!(
        stored_item(&doc, &adjustment)["kind"],
        json!({ "kind": "adjustmentLayer", "width": 48, "height": 18, "rate": { "numerator": 25, "denominator": 1 }, "duration": 4 * s })
    );
    let reel = stored_item(&doc, &offline);
    assert_eq!((reel["kind"]["offline"].clone(), reel["kind"]["info"]["startTimecode"].clone()), (json!(true), json!(90000)));
    assert_eq!(reel["kind"]["info"]["audioStreams"][0]["channels"], 1);
    assert_eq!(reel["metadata"], json!({ "tapeName": "T1", "description": "d" }));

    // Sequence From Clip on the black video.
    run(&mut doc, "project.select", json!({ "items": [black] }));
    let from_clip = run(&mut doc, "sequence.newFromClip", json!({ "items": [black] }));
    assert_eq!((sequence(&doc)["name"].clone(), clips(&doc, "video", 0)[0]["item"].clone()), (json!("Black Video"), black.clone()));
    assert_eq!(sequence(&doc)["id"], from_clip["sequence"]);

    // Bins: a bin with a bin inside, a bin from the selected matte and leader, and a search bin.
    // They are made after the items, as the saved file keeps a bin's items ahead of its bins: an
    // item made after a bin comes back ahead of it when the project is reopened.
    let bin = run(&mut doc, "bin.add", json!({ "name": "Bin 中文" }))["bin"].clone();
    run(&mut doc, "bin.add", json!({ "name": "Inner", "parent": bin }));
    run(&mut doc, "project.select", json!({ "items": [matte, leader] }));
    assert_eq!(run(&mut doc, "bin.addFromSelection", json!({ "items": [matte, leader], "name": "Picked" }))["moved"], 2);
    let searched = run(&mut doc, "bin.addSearch", json!({ "name": "Find bars", "text": "Bars" }));
    assert_eq!(searched["query"]["rows"], json!([{ "column": "all", "op": "contains", "text": "Bars" }]));
    let root = doc.inspect().unwrap()["project"]["root"]["children"].clone();
    let bins: Vec<&Value> = root.as_array().unwrap().iter().filter(|entry| entry["children"].is_array()).collect();
    assert_eq!(bins.len(), 2);
    assert_eq!((bins[0]["name"].clone(), bins[0]["children"][0]["name"].clone()), (json!("Bin 中文"), json!("Inner")));
    let picked: Vec<Value> = bins[1]["children"].as_array().unwrap().iter().map(|entry| entry["item"].clone()).collect();
    assert_eq!((bins[1]["name"].clone(), picked), (json!("Picked"), vec![matte, leader]));
    let search_bins = |doc: &mut FilmDocument| run(doc, "project.searchBins", json!({}));
    assert_eq!(search_bins(&mut doc), json!([{ "bin": searched["bin"], "name": "Find bars", "items": [first_bars, bars] }]));
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
    assert_read_round_trip(&mut doc, "the search bins", search_bins);
}

#[test]
fn projects_from_templates_survive_save_and_reopen() {
    // The host forks a saved project and instantiates the copy before naming the new file.
    let mut doc = project();
    new_matte(&mut doc, "#3366CC");
    run(&mut doc, "file.saveAs", json!({ "path": "/Look.kfilm" }));
    let saved = doc.save(None).unwrap();
    let read = |bytes: &[u8]| kdm_model::file::decode(bytes).unwrap();
    let fork = FilmDocument::fork_file(&saved, "film").unwrap();
    assert_ne!(read(&fork).doc_id, read(&saved).doc_id, "the copy is a document of its own");
    assert_eq!(read(&fork).project, read(&saved).project, "with everything the project holds");
    let params = kition_kit::template::InstantiateFormatParams { now: "2026-12-26T00:00:00Z".into(), ..Default::default() };
    let made = FilmDocument::instantiate_format(&fork, "film", &params).unwrap();
    assert!(made.lossy.is_empty());
    assert_eq!(kdm_model::file::decode(&made.bytes).unwrap().project.items.len(), 4);
    assert_eq!(read(&made.bytes).project, read(&saved).project);
    let own = read(&made.bytes).doc_id;
    assert_ne!(own, read(&saved).doc_id);
    let mut doc = FilmDocument::open("Look.kfilm", &made.bytes).unwrap();
    run(&mut doc, "file.saveAs", json!({ "path": "/From Template 中文.kfilm" }));
    assert_eq!(read(&doc.save(None).unwrap()).doc_id, own, "the new project keeps its identity");
    let opened = doc.inspect().unwrap()["project"].clone();
    assert_eq!((opened["name"].clone(), opened["root"]["name"].clone()), (json!("From Template 中文"), json!("From Template 中文")));
    let names: Vec<Value> = opened["root"]["children"].as_array().unwrap().iter().map(|entry| entry["name"].clone()).collect();
    assert_eq!(names, [json!("Sequence 01"), json!("Cut"), json!("Bars and Tone"), json!("Color Matte")]);
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
}

/// Files lent from the workspace, as a host lends them (`kition_kit::host`): written to a folder of
/// their own for as long as the value lives. One test lends files at a time.
struct Lent {
    dir: std::path::PathBuf,
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl Drop for Lent {
    fn drop(&mut self) {
        kition_kit::host::set_root(None);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Lends `files` (a path in the workspace and its bytes) to every document of this process.
fn lend(files: &[(&str, &[u8])]) -> Lent {
    static HOST: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let lock = HOST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // A folder this call makes: one left by another process is neither used nor deleted.
    let new = |n: u32| std::env::temp_dir().join(format!("kition-film-round-trip-{}-{n}", std::process::id()));
    let made = (0..).map(new).find_map(|dir| match std::fs::create_dir(&dir) {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => None,
        made => Some(made.map(|()| dir)),
    });
    let dir = made.unwrap().unwrap();
    for (path, bytes) in files {
        let file = dir.join(path.trim_start_matches('/'));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
    }
    kition_kit::host::set_root(Some(dir.clone()));
    Lent { dir, _lock: lock }
}

/// A `width` x `height` picture of one colour, as a 24-bit BMP file.
fn bmp(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    picture(width, height, |_, _| rgb)
}

/// A picture of `rgb(x, y)` with `y` from the bottom, as a 24-bit BMP file.
fn picture(width: u32, height: u32, rgb: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
    let row = (width * 3).div_ceil(4) * 4;
    let size = 54 + row * height;
    let mut out = Vec::new();
    out.extend_from_slice(b"BM");
    for value in [size, 0, 54, 40, width, height] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    for value in [0, row * height, 2835, 2835, 0, 0] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    for y in 0..height {
        let mut line: Vec<u8> = (0..width)
            .flat_map(|x| {
                let [r, g, b] = rgb(x, y);
                [b, g, r]
            })
            .collect();
        line.resize(row as usize, 0);
        out.extend_from_slice(&line);
    }
    out
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.51
}

/// The layers of graphic clip `clip`, as List Graphic Layers answers them.
fn layers(doc: &mut FilmDocument, clip: &Value) -> Vec<Value> {
    run(doc, "graphics.list", json!({ "clip": clip }))["layers"].as_array().unwrap().clone()
}

/// Each layer of `clip`, back to front: its text, or the kind of its shape.
fn layer_names(doc: &mut FilmDocument, clip: &Value) -> Vec<String> {
    layers(doc, clip).iter().map(|layer| layer["text"].as_str().or(layer["kind"].as_str()).unwrap().to_owned()).collect()
}

/// Layer `at` of `clip` in the frame: [left, top, right, bottom] of its corners.
fn layer_box(doc: &mut FilmDocument, clip: &Value, at: usize) -> [f64; 4] {
    let layer = &layers(doc, clip)[at];
    let corners: Vec<(f64, f64)> =
        layer["quad"].as_array().unwrap().iter().map(|corner| (corner[0].as_f64().unwrap(), corner[1].as_f64().unwrap())).collect();
    let fold = |pick: fn(&(f64, f64)) -> f64, min: bool| {
        corners.iter().map(pick).fold(if min { f64::MAX } else { f64::MIN }, |a, b| if min { a.min(b) } else { a.max(b) })
    };
    [fold(|c| c.0, true), fold(|c| c.1, true), fold(|c| c.0, false), fold(|c| c.1, false)]
}

/// The union of boxes.
fn union(boxes: &[[f64; 4]]) -> [f64; 4] {
    boxes.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |u, b| [u[0].min(b[0]), u[1].min(b[1]), u[2].max(b[2]), u[3].max(b[3])])
}

/// The edge or centre of `b` that an alignment named `which` lines up.
fn edge(b: [f64; 4], which: &str) -> f64 {
    match which {
        "left" => b[0],
        "top" => b[1],
        "right" => b[2],
        "bottom" => b[3],
        "hcenter" => (b[0] + b[2]) / 2.0,
        "vcenter" => (b[1] + b[3]) / 2.0,
        _ => panic!("no edge {which}"),
    }
}

/// Whether three boxes are spread evenly along `axis` (0 across, 1 down): their centres, or the
/// gaps between them with `space`.
fn evenly_spread(mut boxes: Vec<[f64; 4]>, axis: usize, space: bool) -> bool {
    boxes.sort_by(|a, b| (a[axis] + a[axis + 2]).total_cmp(&(b[axis] + b[axis + 2])));
    let (first, second) = if space {
        (boxes[1][axis] - boxes[0][axis + 2], boxes[2][axis] - boxes[1][axis + 2])
    } else {
        let centre = |b: &[f64; 4]| (b[axis] + b[axis + 2]) / 2.0;
        (centre(&boxes[1]) - centre(&boxes[0]), centre(&boxes[2]) - centre(&boxes[1]))
    };
    near(first, second)
}

/// Parameter `param` of layer `at` of `clip`, as the inspected sequence shows it.
fn layer_param(doc: &mut FilmDocument, clip: &Value, at: usize, param: &str) -> Value {
    let effect = layers(doc, clip)[at]["effectIndex"].as_u64().unwrap() as usize;
    find_clip(doc, clip)["effects"][effect]["params"][param]["value"].clone()
}

#[test]
fn graphic_shapes_and_layer_order_survive_save_and_reopen() {
    let mut doc = project();
    // A rectangle makes a new graphic clip; the other shapes and a vertical text go into it.
    let clip = run(
        &mut doc,
        "graphics.newRectangle",
        json!({ "frame": { "x": 2, "y": 2, "width": 8, "height": 4 }, "time": 0, "duration": 4 * SECOND }),
    )["clip"]
        .clone();
    run(&mut doc, "graphics.newEllipse", json!({ "clip": clip, "frame": { "x": 12, "y": 2, "width": 6, "height": 6 } }));
    run(&mut doc, "graphics.newPolygon", json!({ "clip": clip, "frame": { "x": 20, "y": 2, "width": 8, "height": 8 }, "sides": 5 }));
    run(&mut doc, "graphics.newShape", json!({ "clip": clip, "shape": "path", "points": [[0, 0], [8, 0], [4, 6]], "position": [30, 4] }));
    run(&mut doc, "graphics.newVerticalText", json!({ "clip": clip, "text": "竖排", "position": [50, 2], "fontSize": 8 }));
    assert_eq!(layer_names(&mut doc, &clip), ["Rectangle", "Ellipse", "Polygon", "Path", "竖排"]);
    assert_eq!(layer_param(&mut doc, &clip, 2, "sides").as_f64(), Some(5.0));
    assert_eq!(layer_param(&mut doc, &clip, 3, "points").as_array().map(Vec::len), Some(3));
    assert_eq!(layer_param(&mut doc, &clip, 4, "vertical"), true);
    assert_eq!(layers(&mut doc, &clip)[4]["textKind"], "point");
    assert!(near(layer_box(&mut doc, &clip, 0)[2] - layer_box(&mut doc, &clip, 0)[0], 8.0));

    // Text Layer Type: a text layer made paragraph text.
    let text = run(&mut doc, "graphics.newText", json!({ "clip": clip, "text": "Para 中文", "position": [4, 30], "fontSize": 6 }))["layer"].clone();
    assert_eq!(text, 5);
    assert_eq!(run(&mut doc, "graphics.setTextType", json!({ "clip": clip, "layer": 5, "textKind": "paragraph" }))["changed"], true);
    assert_eq!(layers(&mut doc, &clip)[5]["textKind"], "paragraph");

    // Arrange: to the back, to the front, back again, forward and backward by one; then delete.
    let order = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
    for (command, layer, expected) in [
        ("graphics.arrangeLayer", 5, ["Para 中文", "Rectangle", "Ellipse", "Polygon", "Path", "竖排"]),
        ("graphics.bringToFront", 0, ["Rectangle", "Ellipse", "Polygon", "Path", "竖排", "Para 中文"]),
        ("graphics.sendToBack", 4, ["竖排", "Rectangle", "Ellipse", "Polygon", "Path", "Para 中文"]),
        ("graphics.bringForward", 0, ["Rectangle", "竖排", "Ellipse", "Polygon", "Path", "Para 中文"]),
        ("graphics.sendBackward", 3, ["Rectangle", "竖排", "Polygon", "Ellipse", "Path", "Para 中文"]),
    ] {
        let mut params = json!({ "clip": clip, "layer": layer });
        if command == "graphics.arrangeLayer" {
            params["to"] = json!("back");
        }
        run(&mut doc, command, params);
        assert_eq!(layer_names(&mut doc, &clip), order(&expected[..]), "{command}");
    }
    run(&mut doc, "graphics.deleteLayer", json!({ "clip": clip, "layer": 4 }));
    assert_eq!(layer_names(&mut doc, &clip), ["Rectangle", "竖排", "Polygon", "Ellipse", "Para 中文"]);
    assert_eq!(layers(&mut doc, &clip)[4]["textKind"], "paragraph");

    playhead(&mut doc, 0);
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
}

#[test]
fn graphic_alignment_and_distribution_survive_save_and_reopen() {
    let (w, h) = (f64::from(W), f64::from(H));
    let rectangles = |doc: &mut FilmDocument, frames: [[i64; 4]; 3]| {
        let [x, y, width, height] = frames[0];
        let clip = run(
            doc,
            "graphics.newRectangle",
            json!({ "frame": { "x": x, "y": y, "width": width, "height": height }, "time": 0, "duration": 4 * SECOND }),
        )["clip"]
            .clone();
        for [x, y, width, height] in &frames[1..] {
            run(doc, "graphics.newRectangle", json!({ "clip": clip, "frame": { "x": x, "y": y, "width": width, "height": height } }));
        }
        clip
    };

    // Align Layers, then Align to Frame on one layer, to Group and to Selection on two.
    let mut doc = project();
    let clip = rectangles(&mut doc, [[2, 2, 8, 4], [20, 10, 6, 6], [40, 20, 10, 8]]);
    run(&mut doc, "graphics.align", json!({ "clip": clip, "layers": [0], "horizontal": "right", "vertical": "bottom" }));
    let aligned = layer_box(&mut doc, &clip, 0);
    assert!(near(aligned[2], w) && near(aligned[3], h), "{aligned:?}");
    for (which, target) in [("left", 0.0), ("top", 0.0), ("right", w), ("bottom", h), ("hcenter", w / 2.0), ("vcenter", h / 2.0)] {
        run(&mut doc, &format!("graphics.alignFrame.{which}"), json!({ "clip": clip, "layers": [1] }));
        let b = layer_box(&mut doc, &clip, 1);
        assert!(near(edge(b, which), target), "Align to Frame {which}: {b:?}");
    }
    run(&mut doc, "graphics.selectLayer", json!({ "clip": clip, "layers": [0, 2] }));
    for (which, target) in [("left", 0.0), ("top", 0.0), ("right", w), ("bottom", h), ("hcenter", w / 2.0), ("vcenter", h / 2.0)] {
        let apart = |doc: &mut FilmDocument| {
            let (a, b) = (layer_box(doc, &clip, 0), layer_box(doc, &clip, 2));
            (b[0] - a[0], b[1] - a[1])
        };
        let before = apart(&mut doc);
        run(&mut doc, &format!("graphics.alignGroup.{which}"), json!({ "clip": clip, "layers": [0, 2] }));
        let group = union(&[layer_box(&mut doc, &clip, 0), layer_box(&mut doc, &clip, 2)]);
        assert!(near(edge(group, which), target), "Align to Group {which}: {group:?}");
        let after = apart(&mut doc);
        assert!(near(after.0, before.0) && near(after.1, before.1), "Align to Group {which} keeps the layers apart as they were");
    }
    run(&mut doc, "graphics.selectLayer", json!({ "clip": clip, "layers": [0, 1] }));
    for which in ["left", "top", "right", "bottom", "hcenter", "vcenter"] {
        run(&mut doc, &format!("graphics.alignSelection.{which}"), json!({ "clip": clip, "layers": [0, 1] }));
        let (a, b) = (layer_box(&mut doc, &clip, 0), layer_box(&mut doc, &clip, 1));
        assert!(near(edge(a, which), edge(b, which)), "Align to Selection {which}: {a:?} {b:?}");
    }
    playhead(&mut doc, 0);
    assert_round_trip(&mut doc);

    // Distribute: centres and gaps across, then down.
    let mut doc = project();
    let clip = rectangles(&mut doc, [[2, 2, 4, 4], [10, 20, 8, 6], [50, 8, 6, 10]]);
    run(&mut doc, "graphics.selectLayer", json!({ "clip": clip, "layers": [0, 1, 2] }));
    for (command, axis, space) in [
        ("graphics.distributeHorizontally", 0, false),
        ("graphics.distributeSpaceHorizontally", 0, true),
        ("graphics.distribute", 1, false),
        ("graphics.distributeSpaceVertically", 1, true),
        ("graphics.distributeVertically", 1, false),
    ] {
        let mut params = json!({ "clip": clip, "layers": [0, 1, 2] });
        if command == "graphics.distribute" {
            params["axis"] = json!("vertical");
            params["space"] = json!(false);
        }
        let before: Vec<[f64; 4]> = (0..3).map(|at| layer_box(&mut doc, &clip, at)).collect();
        run(&mut doc, command, params);
        let after: Vec<[f64; 4]> = (0..3).map(|at| layer_box(&mut doc, &clip, at)).collect();
        assert!(after != before, "{command} moves a layer");
        assert!(evenly_spread(after.clone(), axis, space), "{command}: {after:?}");
    }
    playhead(&mut doc, 0);
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
}

#[test]
fn graphic_text_styles_and_keys_survive_save_and_reopen() {
    let mut doc = project();
    let clip = run(
        &mut doc,
        "graphics.newText",
        json!({ "text": "Kition 中文 title", "time": 0, "duration": 4 * SECOND, "track": 1, "fontSize": 10, "position": [4, 20] }),
    )["clip"]
        .clone();
    run(&mut doc, "graphics.newRectangle", json!({ "clip": clip, "frame": { "x": 40, "y": 4, "width": 8, "height": 6 } }));

    // Font size, leading and text alignment keys on the selected text layer.
    run(&mut doc, "graphics.selectLayer", json!({ "clip": clip, "layers": [0] }));
    for (command, size) in
        [("graphics.fontSizeUp", 11.0), ("graphics.fontSizeUp5", 16.0), ("graphics.fontSizeDown", 15.0), ("graphics.fontSizeDown5", 10.0)]
    {
        run(&mut doc, command, json!({}));
        assert_eq!(layer_param(&mut doc, &clip, 0, "fontSize").as_f64(), Some(size), "{command}");
    }
    run(&mut doc, "graphics.fontSizeUp5", json!({}));
    for (command, leading) in
        [("graphics.leadingUp5", 5.0), ("graphics.leadingDown", 4.0), ("graphics.leadingDown5", -1.0), ("graphics.leadingUp", 0.0)]
    {
        run(&mut doc, command, json!({}));
        assert_eq!(layer_param(&mut doc, &clip, 0, "leading").as_f64(), Some(leading), "{command}");
    }
    run(&mut doc, "graphics.leadingUp", json!({}));
    for (command, align) in [("graphics.alignTextRight", "right"), ("graphics.alignTextLeft", "left"), ("graphics.alignTextCenter", "center")] {
        run(&mut doc, command, json!({}));
        assert_eq!(layer_param(&mut doc, &clip, 0, "align"), align, "{command}");
    }
    assert_eq!(layer_param(&mut doc, &clip, 0, "fontSize").as_f64(), Some(15.0));
    assert_eq!(layer_param(&mut doc, &clip, 0, "leading").as_f64(), Some(1.0));

    // Character styles on the first word, then cleared from its last three characters.
    run(
        &mut doc,
        "graphics.setCharStyle",
        json!({ "clip": clip, "layer": 0, "start": 0, "end": 6, "style": { "fauxBold": true, "fill": { "rgb": "#FF0000" }, "fontSize": 14, "underline": true } }),
    );
    let styles = layers(&mut doc, &clip)[0]["styles"].clone();
    assert_eq!((styles[0]["start"].clone(), styles[0]["end"].clone(), styles[0]["fauxBold"].clone()), (json!(0), json!(6), json!(true)), "{styles}");
    run(&mut doc, "graphics.setCharStyle", json!({ "clip": clip, "layer": 0, "start": 3, "end": 6, "clear": true }));
    let styles = layers(&mut doc, &clip)[0]["styles"].clone();
    assert_eq!((styles.as_array().unwrap().len(), styles[0]["end"].clone()), (1, json!(3)), "{styles}");

    // Nudges move the selected rectangle by one or five pixels.
    run(&mut doc, "graphics.selectLayer", json!({ "clip": clip, "layers": [1] }));
    let position = |doc: &mut FilmDocument| {
        let at = &layers(doc, &clip)[1]["position"];
        (at[0].as_f64().unwrap(), at[1].as_f64().unwrap())
    };
    let mut expected = position(&mut doc);
    for (command, dx, dy) in [
        ("graphics.nudgeLeft", -1.0, 0.0),
        ("graphics.nudgeRight5", 5.0, 0.0),
        ("graphics.nudgeUp", 0.0, -1.0),
        ("graphics.nudgeDown5", 0.0, 5.0),
        ("graphics.nudgeRight", 1.0, 0.0),
        ("graphics.nudgeUp5", 0.0, -5.0),
        ("graphics.nudgeDown", 0.0, 1.0),
        ("graphics.nudgeLeft5", -5.0, 0.0),
    ] {
        run(&mut doc, command, json!({}));
        expected = (expected.0 + dx, expected.1 + dy);
        assert_eq!(position(&mut doc), expected, "{command}");
    }
    run(&mut doc, "graphics.nudgeDown5", json!({}));
    assert_eq!(position(&mut doc), (expected.0, expected.1 + 5.0));
    assert_round_trip(&mut doc);

    // Reset All Parameters on the rectangle after scaling it; Reset Duration to three seconds.
    run(&mut doc, "graphics.set", json!({ "clip": clip, "layer": 1, "props": { "scale": 0.5, "rotation": 10 } }));
    assert_eq!(layers(&mut doc, &clip)[1]["scale"].as_f64(), Some(0.5));
    assert_eq!(run(&mut doc, "graphics.resetAllParameters", json!({ "clip": clip, "layers": [1] }))["reset"], 1);
    assert_eq!(layers(&mut doc, &clip)[1]["scale"].as_f64(), Some(1.0));
    assert_eq!(layer_param(&mut doc, &clip, 1, "rotation").as_f64(), Some(0.0));
    run(&mut doc, "graphics.resetDuration", json!({ "clip": clip, "duration": 3 * SECOND }));
    assert_eq!(find_clip(&doc, &clip)["duration"], 3 * SECOND);

    // Reads: List Fonts (without scanning the machine's fonts) and List Fonts Used.
    let fonts = |doc: &mut FilmDocument| run(doc, "font.list", json!({ "system": false }));
    let used = |doc: &mut FilmDocument| run(doc, "graphics.fonts.used", json!({}));
    assert!(fonts(&mut doc).as_array().is_some_and(|fonts| !fonts.is_empty()));
    assert!(used(&mut doc).as_array().is_some_and(|used| !used.is_empty()));
    playhead(&mut doc, 0);
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
    assert_read_round_trip(&mut doc, "List Fonts", fonts);
    assert_read_round_trip(&mut doc, "List Fonts Used", used);
}

#[test]
fn graphic_rolls_responsive_design_and_upgrades_survive_save_and_reopen() {
    let (s, f) = (SECOND, FRAME);
    let mut doc = project();
    let clip = run(
        &mut doc,
        "graphics.newText",
        json!({ "text": "Credits 中文", "time": 0, "duration": 4 * s, "track": 1, "fontSize": 8, "position": [4, 10] }),
    )["clip"]
        .clone();
    run(&mut doc, "graphics.newRectangle", json!({ "clip": clip, "frame": { "x": 40, "y": 20, "width": 8, "height": 6 } }));

    // Roll/Crawl Options, Responsive Design - Time and - Position.
    let rolling = |doc: &mut FilmDocument| run(doc, "graphics.list", json!({ "clip": clip }))["graphic"]["roll"].clone();
    for mode in ["roll", "crawlRight"] {
        run(&mut doc, "graphics.setRoll", json!({ "clip": clip, "mode": mode, "startOffScreen": true, "endOffScreen": true }));
        let set = rolling(&mut doc);
        assert_eq!([&set["mode"], &set["startOffScreen"], &set["endOffScreen"]], [&json!(mode), &json!(true), &json!(true)], "{set}");
        assert_read_round_trip(&mut doc, mode, rolling);
    }
    let roll = run(
        &mut doc,
        "graphics.setRoll",
        json!({ "clip": clip, "mode": "crawlLeft", "startOffScreen": true, "endOffScreen": false, "preroll": 6 * f, "easeIn": 3 * f, "easeOut": 3 * f, "postroll": 6 * f }),
    )["roll"]
        .clone();
    assert!(roll.is_object(), "{roll}");
    assert_eq!(
        [&roll["mode"], &roll["startOffScreen"], &roll["endOffScreen"], &roll["preroll"], &roll["easeIn"], &roll["easeOut"], &roll["postroll"]],
        [&json!("crawlLeft"), &json!(true), &json!(false), &json!(6 * f), &json!(3 * f), &json!(3 * f), &json!(6 * f)],
        "{roll}"
    );
    let timed = run(&mut doc, "graphics.setResponsiveTime", json!({ "clip": clip, "intro": s, "outro": s }));
    assert_eq!(timed["designDuration"], 4 * s);
    let pinned = run(&mut doc, "graphics.pin", json!({ "clip": clip, "layer": 1, "to": 0, "edges": ["left", "top"] }))["pin"].clone();
    let listed = run(&mut doc, "graphics.list", json!({ "clip": clip }));
    assert_eq!(listed["graphic"]["roll"], roll);
    assert_eq!((listed["graphic"]["intro"].clone(), listed["graphic"]["outro"].clone()), (json!(s), json!(s)));
    assert!(pinned.is_object(), "{pinned}");
    assert_eq!(listed["layers"][1]["pin"], pinned);

    // Upgrade to Source Graphic: the clip's item becomes a source graphic.
    let item = run(&mut doc, "graphics.upgradeToSourceGraphic", json!({ "clip": clip }))["item"].clone();
    assert_eq!(
        (find_clip(&doc, &clip)["item"].clone(), run(&mut doc, "graphics.list", json!({ "clip": clip }))["sourceGraphic"].clone()),
        (item.clone(), item)
    );

    // Upgrade Caption to Graphic: the caption becomes a text layer, its italics a style run.
    run(&mut doc, "caption.add", json!({ "text": "Hello <i>there</i>", "time": 2 * s, "duration": s }));
    playhead(&mut doc, 2 * s + 6 * f);
    let upgraded = run(&mut doc, "graphics.upgradeCaption", json!({}));
    assert_eq!(upgraded["upgraded"], 1);
    let caption = upgraded["clips"][0].clone();
    let layer = layers(&mut doc, &caption)[0].clone();
    assert_eq!((layer["text"].clone(), layer["styles"][0]["fauxItalic"].clone()), (json!("Hello there"), json!(true)), "{layer}");
    assert_eq!((find_clip(&doc, &caption)["start"].clone(), find_clip(&doc, &caption)["duration"].clone()), (json!(2 * s), json!(s)));
    assert!(!caption_tracks(&mut doc).to_string().contains("there"), "the caption is gone");

    playhead(&mut doc, 0);
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));

    // Graphics > From File: a picture lent from the workspace, placed above the bars.
    let picture = bmp(4, 2, [0x33, 0x99, 0xFF]);
    let _lent = lend(&[("dot.bmp", picture.as_slice())]);
    let mut doc = project();
    let placed = run(&mut doc, "graphics.newFromFile", json!({ "path": "dot.bmp", "time": s }));
    let clip = find_clip(&doc, &placed["clip"]);
    assert_eq!((clip["item"].clone(), clip["start"].clone()), (placed["item"].clone(), json!(s)));
    assert_eq!(clips(&doc, "video", 1)[0]["clip"], placed["clip"], "the picture is placed above the bars");
    playhead(&mut doc, 0);
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
}

/// The control `id` of the preset clip `clip`, with its value, as List Preset Properties
/// answers it.
fn preset_control(doc: &mut FilmDocument, clip: &Value, id: &str) -> Value {
    run(doc, "graphics.preset.controls", json!({ "clip": clip }))["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|control| control["id"] == id)
        .cloned()
        .unwrap_or_else(|| panic!("no control {id}"))
}

#[test]
fn graphics_presets_survive_save_and_reopen() {
    let mut doc = project();
    let list = |doc: &mut FilmDocument| run(doc, "graphics.preset.list", json!({}));
    let listed = list(&mut doc);
    assert!(listed.as_array().unwrap().iter().any(|preset| preset["id"] == "builtin:lower-third-rule"), "{listed}");

    // Apply a built-in preset with values; set its properties one at a time and together.
    let rule = run(
        &mut doc,
        "graphics.preset.apply",
        json!({ "preset": "builtin:lower-third-rule", "values": { "name": "Ann 中文", "role": "Host" }, "time": 0, "track": 1 }),
    )["clip"]
        .clone();
    assert_eq!(preset_control(&mut doc, &rule, "name")["value"], "Ann 中文");
    assert_eq!(preset_control(&mut doc, &rule, "role")["value"], "Host");
    assert_eq!(run(&mut doc, "graphics.preset.set", json!({ "clip": rule, "control": "role", "value": "Guest" }))["set"], 1);
    run(&mut doc, "graphics.preset.set", json!({ "clip": rule, "values": { "nameSize": 60 } }));
    assert_eq!(preset_control(&mut doc, &rule, "role")["value"], "Guest");
    assert_eq!(preset_control(&mut doc, &rule, "nameSize")["value"].as_f64(), Some(60.0));
    assert!(run(&mut doc, "graphics.list", json!({ "clip": rule })).to_string().contains("Ann 中文"));

    // Export as Graphics Preset into the document's own files, then apply that file.
    let exported = run(&mut doc, "graphics.preset.export", json!({ "clip": rule, "name": "Rule copy", "path": "/Rule.fcgt" }));
    assert_eq!(exported["path"], "/Rule.fcgt");
    let copy = run(&mut doc, "graphics.preset.apply", json!({ "preset": "/Rule.fcgt", "time": 0 }))["clip"].clone();
    let values = |doc: &mut FilmDocument, clip: &Value| -> Vec<(Value, Value)> {
        let answer = run(doc, "graphics.preset.controls", json!({ "clip": clip }));
        answer["controls"].as_array().unwrap().iter().map(|control| (control["id"].clone(), control["value"].clone())).collect()
    };
    // its texts are its properties, and its layers look as those of the clip it was made from
    assert_eq!(values(&mut doc, &copy), [(json!("text1"), json!("Ann 中文")), (json!("text2"), json!("Guest"))]);
    let look = |doc: &FilmDocument, clip: &Value| -> Vec<(Value, Value)> {
        let effects = find_clip(doc, clip)["effects"].clone();
        effects.as_array().unwrap().iter().map(|effect| (effect["effect"].clone(), effect["params"].clone())).collect()
    };
    let kept = look(&doc, &rule);
    assert!(kept.iter().any(|(_, params)| params["fontSize"]["value"].is_number()), "{kept:?}");
    assert_eq!(look(&doc, &copy), kept);
    let first = exported["controls"][0]["id"].as_str().unwrap().to_owned();
    run(&mut doc, "graphics.preset.set", json!({ "clip": copy, "control": first, "value": "From file" }));
    assert_eq!(preset_control(&mut doc, &copy, &first)["value"], "From file");

    // Reads: the preset list, a clip's properties and a thumbnail answer the same.
    let controls = |doc: &mut FilmDocument| run(doc, "graphics.preset.controls", json!({ "clip": rule }));
    let thumbnail = |doc: &mut FilmDocument| run(doc, "graphics.preset.thumbnail", json!({ "preset": "builtin:title-boxed", "width": 32 }));
    assert!(thumbnail(&mut doc)["pngBase64"].as_str().is_some_and(|png| !png.is_empty()));
    playhead(&mut doc, 0);
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
    assert_read_round_trip(&mut doc, "List Graphics Presets", list);
    assert_read_round_trip(&mut doc, "List Preset Properties", controls);
    assert_read_round_trip(&mut doc, "a preset thumbnail", thumbnail);
}

/// The effect `effect` of clip `clip`, as the inspected sequence shows it.
fn effect_of(doc: &FilmDocument, clip: &Value, effect: &str) -> Value {
    find_clip(doc, clip)["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["effect"] == effect)
        .cloned()
        .unwrap_or_else(|| panic!("no {effect} on clip {clip}"))
}

/// The effects of clip `clip`, in order.
fn effect_names(doc: &FilmDocument, clip: &Value) -> Vec<Value> {
    find_clip(doc, clip)["effects"].as_array().unwrap().iter().map(|e| e["effect"].clone()).collect()
}

/// Media time, value and interpolation of each keyframe of `param` of effect `effect`.
fn keyframes(doc: &FilmDocument, clip: &Value, effect: &str, param: &str) -> Vec<(Value, Value, Value)> {
    effect_of(doc, clip, effect)["params"][param]["keyframes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| (k["mediaTime"].clone(), k["value"].clone(), k["interpolation"].clone()))
        .collect()
}

#[test]
fn effect_order_switches_and_keyframes_survive_save_and_reopen() {
    let (s, f) = (SECOND, FRAME);
    let mut doc = project();
    let clip = clips(&doc, "video", 0)[0]["clip"].clone();

    // Effects: applied, moved, switched off, reset and removed.
    run(&mut doc, "effect.apply", json!({ "clips": [clip], "effect": "gaussianBlur" }));
    run(&mut doc, "effect.apply", json!({ "clips": [clip], "effect": "color" }));
    let names = effect_names(&doc, &clip);
    assert_eq!(names[..2], [json!("gaussianBlur"), json!("color")]);
    assert_eq!(run(&mut doc, "effect.move", json!({ "clip": clip, "index": 1, "to": 0 }))["index"], 0);
    assert_eq!(effect_names(&doc, &clip)[..2], [json!("color"), json!("gaussianBlur")]);
    run(&mut doc, "effect.toggleEnabled", json!({ "clip": clip, "index": 1 }));
    assert_eq!(effect_of(&doc, &clip, "gaussianBlur")["enabled"], false);
    run(&mut doc, "effect.setParam", json!({ "clip": clip, "effect": "color", "param": "saturation", "value": 40.0 }));
    assert_eq!(effect_of(&doc, &clip, "color")["params"]["saturation"]["value"], 40.0);
    run(&mut doc, "effect.reset", json!({ "clip": clip, "index": 0 }));
    assert_eq!(effect_of(&doc, &clip, "color")["params"]["saturation"]["value"], 100.0);
    run(&mut doc, "effect.apply", json!({ "clips": [clip], "effect": "tint" }));
    let tint = effect_names(&doc, &clip).iter().position(|name| name == "tint").unwrap();
    run(&mut doc, "effect.remove", json!({ "clip": clip, "index": tint }));
    assert_eq!(
        effect_names(&doc, &clip),
        names
            .iter()
            .map(|name| if name == "gaussianBlur" {
                json!("color")
            } else if name == "color" {
                json!("gaussianBlur")
            } else {
                name.clone()
            })
            .collect::<Vec<_>>()
    );

    // Keyframes on Motion's scale: moved, deleted, given Hold, and edited with influences.
    run(&mut doc, "effect.addKeyframe", json!({ "clip": clip, "effect": "motion", "param": "scale", "time": 0 }));
    for (time, value) in [(s, 1.5), (2 * s, 0.8), (3 * s, 1.2)] {
        run(&mut doc, "effect.setParam", json!({ "clip": clip, "effect": "motion", "param": "scale", "time": time, "value": value }));
    }
    assert_eq!(keyframes(&doc, &clip, "motion", "scale").len(), 4);
    let key = |media: i64| json!({ "clip": clip, "effect": "motion", "param": "scale", "mediaTime": media });
    let with = |mut params: Value, more: Value| {
        for (k, v) in more.as_object().unwrap() {
            params[k] = v.clone();
        }
        params
    };
    run(&mut doc, "effect.moveKeyframe", with(key(s), json!({ "to": s + 6 * f, "value": 1.4 })));
    run(&mut doc, "effect.deleteKeyframe", key(3 * s));
    run(&mut doc, "effect.setInterpolation", with(key(2 * s), json!({ "interpolation": "hold" })));
    run(&mut doc, "effect.setKeyframe", with(key(0), json!({ "value": 1.1, "inInfluence": 0.5, "outInfluence": 0.75 })));
    let keys = keyframes(&doc, &clip, "motion", "scale");
    let shown: Vec<(Value, Value)> = keys.iter().map(|(time, value, _)| (time.clone(), value.clone())).collect();
    assert_eq!(shown, [(json!(0), json!(1.1)), (json!(s + 6 * f), json!(1.4)), (json!(2 * s), json!(0.8))]);
    assert_eq!(keys[2].2, "hold");
    let motion = stored_clip(&doc, &clip)["effects"].as_array().unwrap().iter().find(|e| e["effect"] == "motion").cloned().unwrap();
    let first = motion["params"]["scale"]["keyframes"][0].to_string();
    assert!(first.contains("0.75") && first.contains("0.5"), "the influences are saved: {first}");

    // Toggle Animation starts opacity's keyframes at 1 s.
    run(&mut doc, "effect.toggleAnimation", json!({ "clip": clip, "effect": "opacity", "param": "opacity", "time": s }));
    assert_eq!(keyframes(&doc, &clip, "opacity", "opacity").iter().map(|k| k.0.clone()).collect::<Vec<_>>(), [json!(s)]);

    // A read: List Effects answers the same.
    let list = |doc: &mut FilmDocument| run(doc, "effect.list", json!({ "effect": "Gaussian Blur", "detail": true }));
    assert!(list(&mut doc).to_string().contains("Gaussian Blur"));
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
    assert_read_round_trip(&mut doc, "List Effects", list);
}

/// The masks of clip `clip` at `time` as List Masks answers them, without the mask selection (the
/// session's).
fn mask_list(doc: &mut FilmDocument, clip: &Value, time: i64) -> Vec<Value> {
    run(doc, "mask.list", json!({ "clip": clip, "time": time }))["masks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|mask| {
            let mut mask = mask.clone();
            mask.as_object_mut().unwrap().remove("selected");
            mask
        })
        .collect()
}

/// The points of the vertices of mask `at` of clip `clip` at 0.
fn vertices(doc: &mut FilmDocument, clip: &Value, at: usize) -> Vec<(f64, f64)> {
    mask_list(doc, clip, 0)[at]["path"]["vertices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|vertex| (vertex["p"][0].as_f64().unwrap(), vertex["p"][1].as_f64().unwrap()))
        .collect()
}

#[test]
fn masks_survive_save_and_reopen() {
    let mut doc = project();
    let clip = clips(&doc, "video", 0)[0]["clip"].clone();
    playhead(&mut doc, 0);
    run(&mut doc, "mask.add", json!({ "clip": clip, "shape": "rectangle", "center": [32, 18], "size": [20, 10] }));
    run(&mut doc, "mask.add", json!({ "clip": clip, "shape": "ellipse", "center": [16, 10], "size": [10, 10] }));
    assert_eq!(effect_of(&doc, &clip, "opacity")["masks"], 2);

    // Change Mask: name, inversion, mode, feather, opacity, expansion and tracking method.
    run(
        &mut doc,
        "mask.set",
        json!({ "clip": clip, "mask": 0, "name": "Window 中文", "inverted": true, "mode": "subtract", "feather": 2.0, "opacity": 0.8, "expansion": 1.0, "trackMethod": "positionScaleRotation" }),
    );
    let set = &mask_list(&mut doc, &clip, 0)[0];
    assert_eq!(
        [&set["name"], &set["inverted"], &set["feather"], &set["opacity"], &set["expansion"]],
        [&json!("Window 中文"), &json!(true), &json!(2.0), &json!(0.8), &json!(1.0)],
        "{set}"
    );
    assert_eq!((set["mode"].clone(), set["trackMethod"].clone()), (json!("Subtract"), json!("Position, Scale & Rotation")));

    // Vertices: one moved, one added, one deleted, one made smooth; then the whole mask moved.
    let start = vertices(&mut doc, &clip, 0);
    assert_eq!(start.len(), 4);
    run(&mut doc, "mask.moveVertex", json!({ "clip": clip, "mask": 0, "vertex": 1, "to": [44, 12] }));
    let moved = vertices(&mut doc, &clip, 0);
    assert!(near(moved[1].0, 44.0) && near(moved[1].1, 12.0), "{moved:?}");
    run(&mut doc, "mask.addVertex", json!({ "clip": clip, "mask": 0, "after": 1, "at": [46, 18] }));
    let added = vertices(&mut doc, &clip, 0);
    assert_eq!(added.len(), 5);
    assert!(near(added[2].0, 46.0) && near(added[2].1, 18.0), "{added:?}");
    run(&mut doc, "mask.removeVertex", json!({ "clip": clip, "mask": 0, "vertex": 0 }));
    let removed = vertices(&mut doc, &clip, 0);
    assert_eq!(removed, added[1..]);
    run(&mut doc, "mask.toggleVertexSmooth", json!({ "clip": clip, "mask": 0, "vertex": 1 }));
    let smooth = &mask_list(&mut doc, &clip, 0)[0]["path"]["vertices"][1];
    assert!(smooth["tOut"] != json!([0.0, 0.0]), "the vertex has tangents: {smooth}");
    run(&mut doc, "mask.translate", json!({ "clip": clip, "mask": 0, "delta": [2, 1] }));
    let translated = vertices(&mut doc, &clip, 0);
    for (before, after) in removed.iter().zip(&translated) {
        assert!(near(after.0, before.0 + 2.0) && near(after.1, before.1 + 1.0), "{removed:?} {translated:?}");
    }

    // Delete Mask: the ellipse.
    run(&mut doc, "mask.remove", json!({ "clip": clip, "mask": 1 }));
    assert_eq!(effect_of(&doc, &clip, "opacity")["masks"], 1);

    // Track Selected Mask over six frames forward from 0: the path gets keyframes.
    let tracked = run(&mut doc, "mask.track", json!({ "clip": clip, "mask": 0, "direction": "forward", "frames": 6, "wait": true }));
    assert!(tracked["frames"].is_number(), "{tracked}");
    assert!(!mask_list(&mut doc, &clip, 0)[0]["pathKeyframes"].as_array().unwrap().is_empty(), "{tracked}");

    // A read: List Masks answers the same.
    let list = |doc: &mut FilmDocument| Value::Array(mask_list(doc, &clip, FRAME * 3));
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
    assert_read_round_trip(&mut doc, "List Masks", list);

    // On a picture with detail inside the mask every one of the six frames is tracked.
    let speckled = picture(320, 180, |x, y| {
        let cell = (x / 8).wrapping_mul(73_856_093) ^ (y / 8).wrapping_mul(19_349_663);
        [(cell % 251) as u8, (cell / 7 % 241) as u8, (cell / 3 % 239) as u8]
    });
    let _lent = lend(&[("speckled.bmp", speckled.as_slice())]);
    let mut doc = project();
    run(&mut doc, "sequence.new", json!({ "name": "Large", "width": 320, "height": 180, "fps": 24, "video": 1, "audio": 1 }));
    let still = run(&mut doc, "graphics.newFromFile", json!({ "path": "speckled.bmp", "time": 0 }))["clip"].clone();
    run(&mut doc, "mask.add", json!({ "clip": still, "shape": "rectangle", "center": [160, 90], "size": [160, 100] }));
    run(&mut doc, "mask.set", json!({ "clip": still, "mask": 0, "name": "Tracked" }));
    playhead(&mut doc, 0);
    let tracked = run(&mut doc, "mask.track", json!({ "clip": still, "mask": 0, "direction": "forward", "frames": 6, "wait": true }));
    let status = &tracked["status"];
    assert_eq!((status["done"].clone(), status["total"].clone(), status["finished"].clone()), (json!(6), json!(6), json!(true)), "{tracked}");
    assert!(status["result"]["error"].is_null(), "{tracked}");
    let keys = |doc: &mut FilmDocument| -> Vec<Value> {
        let masks = mask_list(doc, &still, 0);
        assert_eq!((masks.len(), masks[0]["name"].clone()), (1, json!("Tracked")));
        masks[0]["pathKeyframes"].as_array().unwrap().clone()
    };
    // a still counts 29.97 frames a second
    let times: Vec<Value> = (0..=6).map(|at| json!(at * (SECOND / 30_000 * 1001))).collect();
    assert_eq!(keys(&mut doc), times, "a key on the first frame and on each tracked one");
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the tracked keyframes", |doc| Value::Array(keys(doc)));
}

#[test]
fn color_looks_presets_sections_and_matches_survive_save_and_reopen() {
    let s = SECOND;
    let mut doc = project();
    let bars = clips(&doc, "video", 0)[0]["clip"].clone();
    let matte = new_matte(&mut doc, "#CC6633");
    run(&mut doc, "timeline.place", json!({ "item": matte, "track": "V1", "time": 4 * s }));
    let shot = clips(&doc, "video", 0)[1]["clip"].clone();

    // Apply Color Preset, Input LUT and Creative Look from the built-in LUTs, and sections.
    assert_eq!(run(&mut doc, "color.applyPreset", json!({ "clips": [bars], "name": "Neutral Mono" }))["clips"], 1);
    let color = |doc: &FilmDocument, clip: &Value, param: &str| effect_of(doc, clip, "color")["params"][param]["value"].clone();
    assert_eq!(color(&doc, &bars, "saturation"), 0.0);
    let input = "builtin:slog3-sgamut3cine-to-rec709";
    assert_eq!(run(&mut doc, "color.setInputLut", json!({ "clip": bars, "lut": input }))["lut"], input);
    run(&mut doc, "color.setLook", json!({ "clip": bars, "lut": "builtin:look-teal-orange" }));
    assert_eq!((color(&doc, &bars, "inputLut"), color(&doc, &bars, "lookLut")), (json!(input), json!("builtin:look-teal-orange")));
    run(&mut doc, "color.setSection", json!({ "clip": bars, "section": "vignette", "on": false }));
    assert_eq!(color(&doc, &bars, "vignetteOn"), false);
    assert_read_round_trip(&mut doc, "the vignette switched off", |doc| color(doc, &bars, "vignetteOn"));
    run(&mut doc, "color.setSection", json!({ "clip": bars, "section": "vignette", "on": true }));
    run(&mut doc, "color.setSection", json!({ "clip": bars, "section": "basic", "on": false }));
    assert_eq!((color(&doc, &bars, "vignetteOn"), color(&doc, &bars, "basicOn")), (json!(true), json!(false)));
    assert_eq!(effect_names(&doc, &bars).iter().filter(|name| *name == "color").count(), 1, "one Color effect");

    // Apply Match: the matte's shot matched to the bars at 1 s.
    playhead(&mut doc, 5 * s);
    let shown = |doc: &mut FilmDocument| {
        playhead(doc, 5 * s);
        doc.render(0.0, 0.0, 1.0, W, H).unwrap()
    };
    let plain = shown(&mut doc);
    let matched = run(&mut doc, "color.applyMatch", json!({ "clip": shot, "referenceTime": s, "faceDetection": false }));
    assert!(matched["distanceAfter"].as_f64().unwrap() < matched["distanceBefore"].as_f64().unwrap(), "{matched}");
    assert_eq!(color(&doc, &shot, "wheelsOn"), true);
    // the grade of the match is on the clip, changes its picture and is saved
    for (param, answer) in [("wheelShadows", "shadows"), ("wheelMidtones", "midtones"), ("wheelHighlights", "highlights")] {
        for axis in 0..2 {
            let (set, solved) = (color(&doc, &shot, param)[axis].as_f64().unwrap(), matched[answer][axis].as_f64().unwrap());
            assert!((set - solved).abs() < 1e-6, "{param}: {set}, solved {solved}");
        }
    }
    let graded = shown(&mut doc);
    assert!(graded != plain, "the match left the picture as it was: {matched}");
    assert!(shown(&mut reopen(&doc)) == graded, "the matched picture after saving and reopening");

    // Reads: colour spaces, presets, preset thumbnails, LUTs and the scopes answer the same.
    let spaces = |doc: &mut FilmDocument| run(doc, "color.spaces", json!({}));
    let presets = |doc: &mut FilmDocument| run(doc, "color.presets", json!({}));
    let thumbnails = |doc: &mut FilmDocument| {
        playhead(doc, s);
        run(doc, "color.presetThumbnails", json!({ "folder": "Monochrome", "width": 32 }))
    };
    let luts = |doc: &mut FilmDocument| run(doc, "lut.list", json!({}));
    let scopes = |doc: &mut FilmDocument| run(doc, "scope.read", json!({ "time": s, "scopes": ["waveform", "histogram", "vectorscopeYuv"] }));
    assert!(spaces(&mut doc)["colorSpaces"].as_array().is_some_and(|spaces| !spaces.is_empty()));
    assert!(presets(&mut doc)["presets"].to_string().contains("Neutral Mono"));
    assert!(luts(&mut doc)["builtin"].to_string().contains(input));
    assert!(scopes(&mut doc)["histogram"].is_object() || scopes(&mut doc)["histogram"].is_array());
    assert!(thumbnails(&mut doc)["presets"].is_array());
    playhead(&mut doc, 0);
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
    assert_read_round_trip(&mut doc, "List Colour Spaces", spaces);
    assert_read_round_trip(&mut doc, "List Color Presets", presets);
    assert_read_round_trip(&mut doc, "Color Preset Thumbnails", thumbnails);
    assert_read_round_trip(&mut doc, "List LUTs", luts);
    assert_read_round_trip(&mut doc, "the scopes", scopes);
}

/// A 2 x 2 x 2 `.cube` LUT that scales red, green and blue by `gains`.
fn cube(title: &str, gains: [f64; 3]) -> Vec<u8> {
    let mut text = format!("TITLE \"{title}\"\nLUT_3D_SIZE 2\n");
    for b in [0.0, 1.0] {
        for g in [0.0, 1.0] {
            for r in [0.0, 1.0] {
                text.push_str(&format!("{} {} {}\n", r * gains[0], g * gains[1], b * gains[2]));
            }
        }
    }
    text.into_bytes()
}

#[test]
fn lut_removals_survive_save_and_reopen() {
    // A LUT lent from the workspace is imported into the project's library, then removed. What an
    // import adds does not survive the reopen (its LUT text is not saved), so this compares only a
    // library the removal has emptied.
    let cool = cube("Cool", [0.5, 0.8, 1.0]);
    let _lent = lend(&[("cool.cube", cool.as_slice())]);
    let mut doc = project();
    let imported = run(&mut doc, "lut.import", json!({ "path": "cool.cube", "name": "Cool 中文" }));
    let luts = |doc: &mut FilmDocument| run(doc, "lut.list", json!({}));
    let names = |doc: &mut FilmDocument| luts(doc)["library"].as_array().unwrap().iter().map(|lut| lut["name"].clone()).collect::<Vec<_>>();
    assert_eq!(names(&mut doc), [json!("Cool 中文")]);
    run(&mut doc, "lut.remove", json!({ "id": imported["id"] }));
    assert!(names(&mut doc).is_empty());
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
    assert_read_round_trip(&mut doc, "List LUTs", luts);
}

/// What an editor keeps in its host's store: the reference of each LUT's text as `asset`, the name the file gives it.
// regressions/issue-asset-list-names-asset
#[test]
fn the_assets_of_a_project_are_named_as_in_its_file() {
    let cool = cube("Cool", [0.5, 0.8, 1.0]);
    let _lent = lend(&[("cool.cube", cool.as_slice())]);
    let mut doc = project();
    run(&mut doc, "lut.import", json!({ "path": "cool.cube", "name": "Cool" }));
    doc.snapshot().unwrap();
    let assets = doc.assets();
    let reference = assets[0]["asset"].as_str().unwrap_or_else(|| panic!("{assets}")).to_owned();
    assert_eq!(assets, json!([{ "asset": reference, "mime": "text/plain" }]));
    let bytes = doc.asset_bytes(&reference);
    assert!(!bytes.is_empty() && reference == format!("kition-asset:{}", kition_kit::session::sha256_hex(&bytes)));
}

/// The mixer strip `name` (`A1`, `S1`, `Mix`) as Inspect Mixer answers it.
fn strip(doc: &mut FilmDocument, name: &str) -> Value {
    run(doc, "mixer.inspect", json!({}))["strips"]
        .as_array()
        .unwrap()
        .iter()
        .find(|strip| strip["ref"] == name)
        .cloned()
        .unwrap_or_else(|| panic!("no strip {name}"))
}

#[test]
fn mixer_submixes_sends_inserts_and_keyframes_survive_save_and_reopen() {
    let (s, f) = (SECOND, FRAME);
    let mut doc = project();

    // Submixes: one added and kept, one added and deleted.
    assert_eq!(run(&mut doc, "mixer.addSubmix", json!({ "name": "Dialogue 中文", "channels": "stereo" }))["ref"], "S1");
    assert_eq!(run(&mut doc, "mixer.addSubmix", json!({ "name": "Gone" }))["ref"], "S2");
    run(&mut doc, "mixer.deleteSubmix", json!({ "strip": "S2" }));
    let names: Vec<Value> =
        run(&mut doc, "mixer.inspect", json!({}))["strips"].as_array().unwrap().iter().map(|strip| strip["name"].clone()).collect();
    assert!(names.contains(&json!("Dialogue 中文")) && !names.contains(&json!("Gone")), "{names:?}");

    // Sends: A1 to S1, set; A2 to S1, removed.
    assert_eq!(run(&mut doc, "mixer.addSend", json!({ "strip": "A1", "submix": "S1", "level": -6.0, "preFader": true }))["send"], 0);
    run(&mut doc, "mixer.addSend", json!({ "strip": "A2", "submix": "S1" }));
    run(&mut doc, "mixer.setSend", json!({ "strip": "A1", "send": 0, "level": -3.0, "pan": 0.25, "muted": true }));
    run(&mut doc, "mixer.removeSend", json!({ "strip": "A2", "send": 0 }));
    let send = strip(&mut doc, "A1")["sends"][0].clone();
    assert_eq!([&send["level"], &send["pan"], &send["preFader"], &send["muted"]], [&json!(-3.0), &json!(0.25), &json!(true), &json!(true)], "{send}");
    assert!(strip(&mut doc, "A2")["sends"].as_array().unwrap().is_empty());

    // Track effects: on A1 (set), on S1, and on the Mix (removed).
    assert_eq!(run(&mut doc, "mixer.addInsert", json!({ "strip": "A1", "effect": "dynamics", "postFader": true }))["slot"], 0);
    run(&mut doc, "mixer.addInsert", json!({ "strip": "S1", "effect": "studioReverb" }));
    run(&mut doc, "mixer.addInsert", json!({ "strip": "Mix", "effect": "highpass" }));
    run(&mut doc, "mixer.setInsert", json!({ "strip": "A1", "slot": 0, "enabled": false, "params": { "threshold": -30.0 } }));
    run(&mut doc, "mixer.removeInsert", json!({ "strip": "Mix", "slot": 0 }));
    let insert = strip(&mut doc, "A1")["inserts"][0].clone();
    assert_eq!(
        [&insert["effect"], &insert["enabled"], &insert["postFader"], &insert["params"]["threshold"]],
        [&json!("dynamics"), &json!(false), &json!(true), &json!(-30.0)],
        "{insert}"
    );
    assert_eq!(strip(&mut doc, "S1")["inserts"][0]["effect"], "studioReverb");
    assert!(strip(&mut doc, "Mix")["inserts"].as_array().unwrap().is_empty());

    // Track keyframes on A1's volume: added, moved, deleted, and one more through Set Mixer Control.
    for (time, value) in [(0, -6.0), (s, -12.0), (2 * s, 0.0)] {
        run(&mut doc, "mixer.setKeyframe", json!({ "strip": "A1", "lane": "volume", "time": time, "value": value }));
    }
    run(&mut doc, "mixer.moveKeyframe", json!({ "strip": "A1", "lane": "volume", "time": s, "newTime": s + 12 * f, "value": -9.0 }));
    run(&mut doc, "mixer.deleteKeyframe", json!({ "strip": "A1", "lane": "volume", "time": 2 * s }));
    run(&mut doc, "mixer.setValue", json!({ "strip": "A1", "lane": "volume", "value": -3.0, "time": 3 * s }));
    assert_eq!(strip(&mut doc, "A1")["lanes"]["volume"], json!([[0, -6.0], [s + 12 * f, -9.0], [3 * s, -3.0]]));

    // Set Mixer Control without keyframes sets A2's pan; Clear Track Keyframes leaves A2's volume at its keyframe's value.
    run(&mut doc, "mixer.setValue", json!({ "strip": "A2", "lane": "pan", "value": -0.5 }));
    run(&mut doc, "mixer.setKeyframe", json!({ "strip": "A2", "lane": "volume", "time": s, "value": -20.0 }));
    run(&mut doc, "mixer.clearLane", json!({ "strip": "A2", "lane": "volume" }));
    let a2 = strip(&mut doc, "A2");
    assert_eq!((a2["pan"].clone(), a2["volume"].clone(), a2["lanes"]["volume"].clone()), (json!(-0.5), json!(-20.0), Value::Null), "{a2}");

    // Write Automation Points on S1's volume.
    assert!(run(&mut doc, "mixer.writeAutomation", json!({ "strip": "S1", "lane": "volume", "points": [[0, -10.0], [2 * s, -10.0], [3 * s, -4.0]] }))["keyframes"].as_u64().unwrap() >= 2);
    assert!(!strip(&mut doc, "S1")["lanes"]["volume"].as_array().unwrap().is_empty());

    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
}

#[test]
fn mixer_automation_passes_survive_save_and_reopen() {
    let (s, f) = (SECOND, FRAME);
    let mut doc = project();
    let sound = clips(&doc, "audio", 0)[0]["clip"].clone();

    // Touch and release without a pass: the held value is set once.
    assert_eq!(run(&mut doc, "mixer.touch", json!({ "strip": "A2", "lane": "volume", "value": -4.0, "time": 0 }))["recording"], false);
    run(&mut doc, "mixer.release", json!({ "strip": "A2", "lane": "volume", "time": 0 }));
    assert_eq!(strip(&mut doc, "A2")["volume"], -4.0);

    // A pass in Latch on A1: the touched value holds from the touch to the stop.
    run(&mut doc, "mixer.setStrip", json!({ "strip": "A1", "mode": "latch" }));
    assert_eq!(run(&mut doc, "mixer.recordStart", json!({ "time": 0 }))["recording"], true);
    assert_eq!(run(&mut doc, "mixer.touch", json!({ "strip": "A1", "lane": "volume", "value": -6.0, "time": 0 }))["recording"], true);
    run(&mut doc, "mixer.release", json!({ "strip": "A1", "lane": "volume", "time": s }));
    assert_eq!(run(&mut doc, "mixer.recordStop", json!({ "time": 2 * s }))["lanes"], 1);
    let volume = strip(&mut doc, "A1")["lanes"]["volume"].clone();
    let points = volume.as_array().unwrap();
    assert_eq!((points.first().cloned(), points.last().cloned()), (Some(json!([0, -6.0])), Some(json!([2 * s, -6.0]))), "{volume}");

    // A pass in Touch on A2's pan, with the Audio Clip Mixer in Touch on A1: clip keyframes.
    run(&mut doc, "mixer.setStrip", json!({ "strip": "A2", "mode": "touch" }));
    run(&mut doc, "clipMixer.setMode", json!({ "track": "A1", "mode": "touch" }));
    run(&mut doc, "mixer.recordStart", json!({ "time": 0 }));
    for time in [s, s + 12 * f] {
        run(&mut doc, "mixer.touch", json!({ "strip": "A2", "lane": "pan", "value": 0.5, "time": time }));
        run(&mut doc, "clipMixer.touch", json!({ "track": "A1", "lane": "clip.volume", "value": -8.0, "time": time }));
    }
    run(&mut doc, "mixer.release", json!({ "strip": "A2", "lane": "pan", "time": 2 * s }));
    run(&mut doc, "clipMixer.release", json!({ "track": "A1", "lane": "clip.volume", "time": 2 * s }));
    assert_eq!(run(&mut doc, "mixer.recordStop", json!({ "time": 3 * s }))["lanes"], 2);
    assert!(!strip(&mut doc, "A2")["lanes"]["pan"].as_array().unwrap().is_empty());
    assert!(!effect_of(&doc, &sound, "volume")["params"]["level"]["keyframes"].as_array().unwrap().is_empty(), "clip keyframes");
    // Both hold the touched value from the touch to the release at 2 s, not to the end of the pass,
    // and then go back to where they were.
    let passes = |doc: &mut FilmDocument| -> [Vec<(i64, f64)>; 2] {
        let pan = strip(doc, "A2")["lanes"]["pan"].clone();
        let level = keyframes(doc, &sound, "volume", "level");
        [
            pan.as_array().unwrap().iter().map(|key| (key[0].as_i64().unwrap(), key[1].as_f64().unwrap())).collect(),
            level.iter().map(|(time, value, _)| (time.as_i64().unwrap(), value.as_f64().unwrap())).collect(),
        ]
    };
    for (keys, held) in passes(&mut doc).iter().zip([0.5, -8.0]) {
        let at_held: Vec<i64> = keys.iter().filter(|(_, value)| (value - held).abs() < 1e-6).map(|(time, _)| *time).collect();
        assert_eq!((at_held.first(), at_held.last()), (Some(&s), Some(&(2 * s))), "{keys:?}");
        let (time, value) = *keys.iter().find(|(time, _)| *time > 2 * s).unwrap();
        assert!(time == 3 * s && value.abs() < 1e-6, "{keys:?}");
    }
    assert_read_round_trip(&mut doc, "the passes", |doc| json!(passes(doc)));
    // The Audio Clip Mixer's mode belongs to the session, not the file: it goes back to Read.
    run(&mut doc, "clipMixer.setMode", json!({ "track": "A1", "mode": "read" }));

    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
}

/// The clips' audio mixing as Inspect Audio Mixing answers it, without the presets (the user's
/// preset library is a preference, not part of the project).
fn audio_mixing(doc: &mut FilmDocument, clips: &[&Value]) -> Value {
    run(doc, "audioMixing.inspect", json!({ "clips": clips }))["clips"].clone()
}

#[test]
fn audio_mixing_types_presets_loudness_and_ducking_survive_save_and_reopen() {
    let mut doc = project();
    let bars = clips(&doc, "video", 0)[0]["item"].clone();
    run(&mut doc, "timeline.place", json!({ "item": bars, "track": "V2", "audioTrack": "A2", "time": 0 }));
    let (dialogue, music) = (clips(&doc, "audio", 0)[0]["clip"].clone(), clips(&doc, "audio", 1)[0]["clip"].clone());

    // Dialogue: type, a preset, a repair setting, Auto-Match and a saved preset's name.
    assert_eq!(run(&mut doc, "audioMixing.setType", json!({ "clips": [dialogue], "kind": "dialogue" }))["kind"], "dialogue");
    run(&mut doc, "audioMixing.applyPreset", json!({ "clips": [dialogue], "preset": "Podcast Voice" }));
    let names = effect_names(&doc, &dialogue);
    for effect in ["highpass", "deesser", "dynamics", "parametricEq", "speechEnhance"] {
        assert!(names.contains(&json!(effect)), "{effect}: {names:?}");
    }
    run(&mut doc, "audioMixing.set", json!({ "clips": [dialogue], "values": { "repair.noise.on": true, "repair.noise.amount": 4.0 } }));
    let repair = audio_mixing(&mut doc, &[&dialogue])[0]["settings"]["repair"]["noise"].clone();
    assert_eq!((repair["on"].clone(), repair["amount"].clone()), (json!(true), json!(4.0)), "{repair}");
    let matched = run(&mut doc, "audioMixing.autoMatch", json!({ "clips": [dialogue] }))["clips"][0].clone();
    assert_eq!(matched["target"].as_f64(), Some(-23.0), "{matched}");
    assert!((find_clip(&doc, &dialogue)["gain"].as_f64().unwrap() - matched["gain"].as_f64().unwrap()).abs() < 1e-3, "{matched}");
    assert_eq!(run(&mut doc, "audioMixing.savePreset", json!({ "clips": [dialogue], "name": "My Voice 中文" }))["kind"], "dialogue");
    let mixed = audio_mixing(&mut doc, &[&dialogue])[0].clone();
    assert_eq!(mixed["kind"], "dialogue");
    assert_eq!(mixed["settings"]["preset"], "My Voice 中文", "{mixed}");

    // Music: type, ducking settings, and Generate Ducking Keyframes under the dialogue.
    run(&mut doc, "audioMixing.setType", json!({ "clips": [music], "kind": "music" }));
    run(&mut doc, "audioMixing.set", json!({ "clips": [music], "values": { "ducking.enabled": true, "ducking.reduce": -15.0 } }));
    let ducking = audio_mixing(&mut doc, &[&music])[0]["settings"]["ducking"].clone();
    assert_eq!((ducking["enabled"].clone(), ducking["reduce"].clone()), (json!(true), json!(-15.0)), "{ducking}");
    let ducked = run(&mut doc, "audioMixing.generateDucking", json!({ "clips": [music] }))["clips"][0].clone();
    assert!(!ducked["keyframes"].as_array().unwrap().is_empty(), "{ducked}");
    assert!(!effect_of(&doc, &music, "volume")["params"]["level"]["keyframes"].as_array().unwrap().is_empty());

    let inspect = |doc: &mut FilmDocument| audio_mixing(doc, &[&dialogue, &music]);
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
    assert_read_round_trip(&mut doc, "Inspect Audio Mixing", inspect);

    // Clear Audio Type after a sound-effects preset.
    let mut doc = project();
    let sound = clips(&doc, "audio", 0)[0]["clip"].clone();
    run(&mut doc, "audioMixing.setType", json!({ "clips": [sound], "kind": "sfx" }));
    run(&mut doc, "audioMixing.applyPreset", json!({ "clips": [sound], "preset": "From the Left" }));
    let left = audio_mixing(&mut doc, &[&sound])[0].clone();
    assert_eq!(left["kind"], "sfx");
    assert_eq!((left["settings"]["pan"]["enabled"].clone(), left["settings"]["pan"]["value"].as_f64()), (json!(true), Some(-0.6)), "{left}");
    assert_read_round_trip(&mut doc, "the preset's pan", |doc| audio_mixing(doc, &[&sound]));
    let placed = clips(&doc, "audio", 0);
    let place = |clip: &Value| ["clip", "item", "start", "duration", "sourceIn", "link"].map(|field| clip[field].clone());
    run(&mut doc, "audioMixing.clearType", json!({ "clips": [sound] }));
    assert!(audio_mixing(&mut doc, &[&sound])[0]["kind"].is_null());
    let after = clips(&doc, "audio", 0);
    assert_eq!((after.len(), place(&after[0])), (1, place(&placed[0])), "the sound stays where it was");
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
}

#[test]
fn voice_over_recordings_survive_save_and_reopen() {
    use kition_film_engine::{Services, Session, commands, voiceover::SyntheticInput};
    use std::sync::{Arc, Mutex};

    // FilmDocument has no input device. Record in a hosted engine session with an explicit
    // synthetic input and hand its project and recorded WAV to the kit, as a host would.
    #[derive(Default)]
    struct Files(Mutex<std::collections::HashMap<String, Vec<u8>>>);
    impl Services for Files {
        fn read_file(&self, path: &str) -> std::io::Result<Vec<u8>> {
            self.0.lock().unwrap().get(path).cloned().ok_or_else(|| std::io::ErrorKind::NotFound.into())
        }
        fn write_file(&self, path: &str, bytes: &[u8]) -> std::io::Result<()> {
            self.0.lock().unwrap().insert(path.to_owned(), bytes.to_vec());
            Ok(())
        }
    }

    let s = SECOND;
    let files = Arc::new(Files::default());
    let mut host = Session::for_host(files.clone());
    host.execute("file.newProject", json!({ "name": "Edit" })).unwrap();
    host.execute("sequence.new", json!({ "name": "Cut", "width": W, "height": H, "fps": 24, "video": 2, "audio": 2 })).unwrap();
    let start = json!({ "track": "A2", "time": s });
    assert!(host.execute("audio.voiceover.start", start.clone()).is_err());
    host.voiceover.input = Some(Box::new(SyntheticInput::clicks()));
    let started = host.execute("audio.voiceover.start", start).unwrap();
    assert_eq!(started["recording"], true);
    let stopped = host.execute("audio.voiceover.stop", json!({ "time": 2 * s })).unwrap();
    assert_eq!(stopped["placed"], true, "{stopped}");
    let before = commands::inspect_sequence(&host, host.state.active_sequence.unwrap(), host.active_sequence().unwrap());
    assert_eq!(before["audio"][1]["items"][0]["clip"], stopped["clip"]);
    let path = stopped["path"].as_str().unwrap();
    let recording = files.0.lock().unwrap().remove(path).unwrap();
    let _lent = lend(&[(path, recording.as_slice())]);
    let mut doc = FilmDocument::open("Edit.kfilm", &host.file_bytes().unwrap()).unwrap();
    assert_eq!(clips(&doc, "audio", 1)[0], before["audio"][1]["items"][0]);
    let placed = find_clip(&doc, &stopped["clip"]);
    assert_eq!((placed["item"].clone(), placed["start"].clone(), placed["duration"].clone()), (stopped["item"].clone(), json!(s), json!(s)));
    assert_eq!(clips(&doc, "audio", 1)[0]["clip"], stopped["clip"], "the recording is on A2");
    // what was recorded is heard where it lies, and nothing around it
    let peak =
        |doc: &FilmDocument, from: f64| doc.audio(from, doc.audio_rate() / 2).unwrap().iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    for doc in [&doc, &reopen(&doc)] {
        assert!(peak(doc, 1.0) > 0.05 && peak(doc, 1.5) > 0.05, "the recording is silent: {} {}", peak(doc, 1.0), peak(doc, 1.5));
        assert_eq!((peak(doc, 0.5), peak(doc, 2.0)), (0.0, 0.0));
    }
    playhead(&mut doc, 0);
    assert_round_trip(&mut doc);
    assert_read_round_trip(&mut doc, "the saved project", |doc| stored(doc));
}
