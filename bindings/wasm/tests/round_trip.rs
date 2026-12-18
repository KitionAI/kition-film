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

/// Clip `id` as the saved file stores it, in whichever sequence holds it.
fn stored_clip(doc: &FilmDocument, id: &Value) -> Value {
    let project = stored(doc);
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

    // Clear Poster Frame on the matte.
    run(&mut doc, "project.select", json!({ "items": [matte] }));
    run(&mut doc, "clip.setPosterFrame", json!({ "id": matte, "time": SECOND }));
    assert_eq!(stored_item(&doc, &matte)["metadata"]["Poster Frame"], SECOND.to_string());
    run(&mut doc, "clip.clearPosterFrame", json!({ "id": matte }));
    assert!(stored_item(&doc, &matte)["metadata"]["Poster Frame"].is_null());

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
    placed_multicam(&mut doc);
    assert_eq!(run(&mut doc, "clip.multicamFlatten", json!({}))["flattened"], 2);
    assert_eq!(clips(&doc, "video", 1)[0]["item"], bars);
    assert_round_trip(&mut doc);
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
