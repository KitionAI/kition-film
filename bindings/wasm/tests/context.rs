//! An agent's call says which sequence, time and clips it acts on, and leaves the editor as it was
//! (the kit takes an agent's times in ticks, `kdm.Tick`; Kition reads them from the agent's
//! seconds). The kit's editor-state hooks (`editor_state`, `set_context`,
//! `restore_editor_state`) are driven here as `kition-kits` drives them for a `film_run`: save the
//! state, set each step's `at.part` (`{sequence}`), `at.time` (seconds) and `on` (ids) before it,
//! run it as the agent, and put the state back after the run.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_film_engine::Origin;
use kition_film_kit::FilmDocument;
use kition_kit::{CallContext, EditorState, KitDocument};
use serde_json::{Value, json};

const SECOND: i64 = 254_016_000_000;

fn run(doc: &mut FilmDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))
}

/// What an agent's step runs through: `executeAs` with an agent's origin.
fn agent(doc: &mut FilmDocument, command: &str, params: Value) -> Result<Value, String> {
    doc.execute_as(command, params, &Origin::agent("agent:test"))
}

fn context(on: &[u64], sequence: Option<u64>, time: Option<f64>) -> CallContext {
    CallContext { on: on.iter().map(|id| json!(id)).collect(), part: sequence.map(|id| json!({ "sequence": id })), time }
}

/// Two 24 fps sequences. "Main" (open): a red matte 0-2 s and a blue one 2-4 s on V1. "Other": a
/// green matte 0-3 s on V1. The playhead of Main is at 1 s, the red clip is selected, and no
/// project item.
struct Fixture {
    doc: FilmDocument,
    main: u64,
    other: u64,
    red: u64,
    blue: u64,
    green: u64,
    green_item: u64,
}

fn fixture() -> Fixture {
    let mut doc = FilmDocument::create("Edit.kfilm", 320, 180).unwrap();
    let other = run(&mut doc, "sequence.new", json!({ "name": "Other", "width": 320, "height": 180, "fps": 24 }))["sequence"].as_u64().unwrap();
    let green_item =
        run(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": "#00FF00"}, "duration": 762048000000_i64 }))["item"].as_u64().unwrap();
    let green = run(&mut doc, "timeline.place", json!({ "item": green_item, "track": "V1", "time": 0 }))["clips"][0].as_u64().unwrap();
    let main = run(&mut doc, "sequence.new", json!({ "name": "Main", "width": 320, "height": 180, "fps": 24 }))["sequence"].as_u64().unwrap();
    let mut clips = Vec::new();
    for (color, seconds) in [("#ff0000", 0), ("#0000ff", 2)] {
        let matte = run(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": color}, "duration": 508032000000_i64 }))["item"].clone();
        clips.push(
            run(&mut doc, "timeline.place", json!({ "item": matte, "track": "V1", "time": i64::from(seconds) * 254_016_000_000 }))["clips"][0]
                .as_u64()
                .unwrap(),
        );
    }
    run(&mut doc, "playhead.set", json!({ "time": 254016000000_i64 }));
    run(&mut doc, "timeline.select", json!({ "clips": [clips[0]] }));
    run(&mut doc, "project.select", json!({ "items": [] }));
    Fixture { doc, main, other, red: clips[0], blue: clips[1], green, green_item }
}

/// The id an agent writes (`track:<n>`) of track `label` (`V1`, `V2`) of sequence `sequence`, as
/// the agent's read gives it.
fn track_id(doc: &FilmDocument, sequence: u64, label: &str) -> String {
    let read = doc.inspect().unwrap();
    let sequence = read["sequences"].as_array().unwrap().iter().find(|q| q["id"] == format!("sequence:{sequence}")).unwrap();
    sequence["tracks"].as_array().unwrap().iter().find(|t| t["label"] == label).unwrap()["id"].as_str().unwrap().to_owned()
}

/// The open sequence, its playhead, and the timeline selection, as `inspect` answers them.
fn editor(doc: &FilmDocument) -> (Value, Value, Value) {
    let inspected = doc.inspect().unwrap();
    (inspected["sequence"]["id"].clone(), inspected["playhead"].clone(), inspected["sequence"]["selection"].clone())
}

/// The clips on V1 of the open sequence, as (clip, start, duration) in ticks.
fn v1(doc: &FilmDocument) -> Vec<(u64, i64, i64)> {
    doc.inspect().unwrap()["sequence"]["video"][0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|clip| (clip["clip"].as_u64().unwrap(), clip["start"].as_i64().unwrap(), clip["duration"].as_i64().unwrap()))
        .collect()
}

/// Setting a context the document is already in and restoring the state saved before change
/// nothing in the document, what `inspect` answers, or the editor state (kition-sdk's check).
#[test]
fn the_hooks_are_no_edit() {
    let mut f = fixture();
    let now = context(&[f.red], Some(f.main), Some(1.0));
    kition_kit::testing::check_context(&mut f.doc, &now, kition_film_kit::EDITOR_STATE).unwrap();
    // Project items select in the Project panel.
    run(&mut f.doc, "timeline.select", json!({ "clips": [] }));
    run(&mut f.doc, "project.select", json!({ "items": [f.green_item] }));
    kition_kit::testing::check_context(&mut f.doc, &context(&[f.green_item], None, None), kition_film_kit::EDITOR_STATE).unwrap();
}

/// A context that moves the editor: another sequence, a time in it and its clip; restoring puts
/// back the open sequence, both playheads and the selection, and no hook is an edit.
#[test]
fn a_context_moves_the_editor_and_restoring_puts_it_back() {
    let mut f = fixture();
    let saved = f.doc.editor_state();
    assert!(!saved.is_null(), "the kit keeps editor state");
    let (revision, dirty, history) = (f.doc.revision(), f.doc.dirty(), f.doc.inspect().unwrap()["canUndo"].clone());
    f.doc.set_context(&context(&[f.green], Some(f.other), Some(2.5))).unwrap();
    assert_eq!(editor(&f.doc), (json!(f.other), json!(SECOND * 5 / 2), json!([f.green])));
    assert_eq!((f.doc.revision(), f.doc.dirty()), (revision, dirty), "setting the context is no edit");
    f.doc.restore_editor_state(&saved).unwrap();
    assert_eq!(editor(&f.doc), (json!(f.main), json!(SECOND), json!([f.red])));
    assert_eq!((f.doc.revision(), f.doc.dirty(), f.doc.inspect().unwrap()["canUndo"].clone()), (revision, dirty, history));
    assert_eq!(f.doc.editor_state(), saved);
}

fn selected_middle_mask() -> (FilmDocument, u64) {
    let Fixture { mut doc, red, .. } = fixture();
    for (x, name) in [(40, "A"), (120, "B"), (200, "C")] {
        run(&mut doc, "mask.add", json!({"clip":red,"shape":"ellipse","center":[x,60],"size":[20,20]}));
        run(&mut doc, "mask.set", json!({"name":name}));
    }
    run(&mut doc, "mask.select", json!({"clip":red,"effect":"opacity","mask":1}));
    (doc, red)
}

#[test]
fn temporary_mask_deletion_does_not_select_the_next_mask() {
    let (mut doc, clip) = selected_middle_mask();
    doc.execute_as("mask.remove", json!({"clip":clip,"effect":"opacity","mask":1}), &Origin::system("script")).unwrap();
    assert!(doc.editor_state()["filmState"]["selectedMask"].is_null());
    assert!(doc.execute("mask.set", json!({"name":"Unexpected"})).is_err());
    let masks = run(&mut doc, "mask.list", json!({"clip":clip}));
    assert_eq!(masks["masks"][1]["name"], "C");
}

#[test]
fn temporary_mask_deletion_keeps_the_next_edit_on_a_surviving_mask() {
    for (removed, expected) in [(2, ["A", "Edited"]), (0, ["Edited", "C"])] {
        let (mut doc, clip) = selected_middle_mask();
        doc.execute_as("mask.remove", json!({"clip":clip,"effect":"opacity","mask":removed}), &Origin::system("script")).unwrap();
        run(&mut doc, "mask.set", json!({"name":"Edited"}));
        let masks = run(&mut doc, "mask.list", json!({"clip":clip}));
        assert_eq!(masks["masks"][0]["name"], expected[0], "removed {removed}");
        assert_eq!(masks["masks"][1]["name"], expected[1], "removed {removed}");
    }
}

#[test]
fn temporary_mask_batch_preserves_the_mask_when_a_sibling_moves() {
    let (mut doc, clip) = selected_middle_mask();
    doc.model_batch(&json!({
        "origin":{"kind":"person","principal":"person:local"},
        "ops":[{"op":"command","id":"mask.remove","on":[clip],"params":{"effect":"opacity","mask":0}}]
    }))
    .unwrap();
    run(&mut doc, "mask.set", json!({"name":"Edited"}));
    let masks = run(&mut doc, "mask.list", json!({"clip":clip}));
    assert_eq!(masks["masks"][0]["name"], "Edited");
    assert_eq!(masks["masks"][1]["name"], "C");
}

#[test]
fn temporary_mask_rename_and_an_explicit_edit_on_another_clip_keep_the_selection() {
    let (mut doc, clip) = selected_middle_mask();
    let other = v1(&doc)[1].0;
    let script = Origin::system("script");
    doc.execute_as("mask.set", json!({"clip":clip,"effect":"opacity","mask":1,"name":"Renamed"}), &script).unwrap();
    doc.execute_as("mask.add", json!({"clip":other,"shape":"ellipse","center":[40,60],"size":[20,20]}), &script).unwrap();
    run(&mut doc, "mask.set", json!({"inverted":true}));
    let masks = run(&mut doc, "mask.list", json!({"clip":clip}));
    assert_eq!(masks["masks"][1]["name"], "Renamed");
    assert_eq!(masks["masks"][1]["inverted"], true);
    assert_eq!(run(&mut doc, "mask.list", json!({"clip":other}))["masks"][0]["inverted"], false);
}

#[test]
fn mask_history_undo_keeps_the_selected_mask_when_a_sibling_returns() {
    let (mut doc, clip) = selected_middle_mask();
    run(&mut doc, "mask.remove", json!({"clip":clip,"effect":"opacity","mask":0}));
    run(&mut doc, "mask.select", json!({"clip":clip,"effect":"opacity","mask":0}));
    assert!(doc.undo().unwrap().0);
    run(&mut doc, "mask.set", json!({"name":"Edited"}));
    let masks = run(&mut doc, "mask.list", json!({"clip":clip}));
    assert_eq!(masks["masks"][0]["name"], "A");
    assert_eq!(masks["masks"][1]["name"], "Edited");
}

#[test]
fn mask_history_redo_clears_the_deleted_selection() {
    let (mut doc, clip) = selected_middle_mask();
    run(&mut doc, "mask.remove", json!({"clip":clip,"effect":"opacity","mask":1}));
    run(&mut doc, "edit.undo", json!({}));
    run(&mut doc, "mask.select", json!({"clip":clip,"effect":"opacity","mask":1}));
    run(&mut doc, "edit.redo", json!({}));
    assert!(doc.editor_state()["filmState"]["selectedMask"].is_null());
    assert!(doc.execute("mask.set", json!({"name":"Unexpected"})).is_err());
    assert_eq!(run(&mut doc, "mask.list", json!({"clip":clip}))["masks"][1]["name"], "C");
}

#[test]
fn mask_restoring_a_snapshot_after_deleting_then_adding_does_not_target_a_sibling() {
    let (mut doc, clip) = selected_middle_mask();
    let saved = doc.editor_state();
    run(&mut doc, "mask.remove", json!({"clip":clip,"effect":"opacity","mask":1}));
    run(&mut doc, "mask.add", json!({"clip":clip,"shape":"ellipse","center":[250,60],"size":[20,20]}));
    run(&mut doc, "mask.set", json!({"name":"D"}));
    doc.restore_editor_state(&saved).unwrap();
    assert!(doc.editor_state()["filmState"]["selectedMask"].is_null());
    assert!(doc.execute("mask.set", json!({"name":"Unexpected"})).is_err());
    assert_eq!(run(&mut doc, "mask.list", json!({"clip":clip}))["masks"][1]["name"], "C");
}

#[test]
fn mask_restore_after_a_sibling_deletion_rejects_indistinguishable_copies() {
    let (mut doc, clip) = selected_middle_mask();
    run(&mut doc, "mask.add", json!({"clip":clip,"shape":"ellipse","center":[120,60],"size":[20,20]}));
    run(&mut doc, "mask.set", json!({"name":"B"}));
    run(&mut doc, "mask.select", json!({"clip":clip,"effect":"opacity","mask":1}));
    let saved = doc.editor_state();
    run(&mut doc, "mask.remove", json!({"clip":clip,"effect":"opacity","mask":0}));
    doc.restore_editor_state(&saved).unwrap();
    assert!(doc.editor_state()["filmState"]["selectedMask"].is_null());
}

fn masked_effects(second: &str) -> (FilmDocument, u64) {
    let Fixture { mut doc, red, .. } = fixture();
    for (index, effect, name, x) in [(0, "gaussianBlur", "Left", 40), (1, second, "Right", 180)] {
        run(&mut doc, "effect.apply", json!({"clips":[red],"effect":effect}));
        run(&mut doc, "mask.add", json!({"clip":red,"effect":index,"shape":"ellipse","center":[x,60],"size":[20,20]}));
        run(&mut doc, "mask.set", json!({"name":name}));
    }
    run(&mut doc, "mask.select", json!({"clip":red,"effect":0,"mask":0}));
    (doc, red)
}

#[test]
fn mask_selection_follows_the_effect_through_move_undo_and_redo() {
    for second in ["tint", "gaussianBlur"] {
        let (mut doc, clip) = masked_effects(second);
        run(&mut doc, "effect.move", json!({"clip":clip,"index":0,"to":1}));
        assert_eq!(doc.editor_state()["filmState"]["selectedMask"]["effect"], 1);
        assert!(doc.undo().unwrap().0);
        assert_eq!(doc.editor_state()["filmState"]["selectedMask"]["effect"], 0);
        run(&mut doc, "edit.redo", json!({}));
        run(&mut doc, "mask.set", json!({"name":"Edited"}));
        let masks = run(&mut doc, "mask.list", json!({"clip":clip}));
        assert_eq!(masks["masks"][0]["name"], "Right");
        assert_eq!(masks["masks"][1]["name"], "Edited");
    }
}

#[test]
fn mask_selection_is_cleared_when_its_effect_is_removed() {
    for script in [true, false] {
        let (mut doc, clip) = masked_effects("gaussianBlur");
        let params = json!({"clip":clip,"index":0});
        if script {
            doc.execute_as("effect.remove", params, &Origin::system("script")).unwrap();
        } else {
            run(&mut doc, "effect.remove", params);
        }
        assert!(doc.execute("mask.set", json!({"name":"Unexpected"})).is_err());
        let masks = run(&mut doc, "mask.list", json!({"clip":clip}));
        assert_eq!(masks["masks"][0]["name"], "Right");
        assert_eq!(masks["masks"][0]["selected"], false);
    }
}

#[test]
fn mask_selection_survives_removing_an_earlier_effect_in_a_batch() {
    let (mut doc, clip) = masked_effects("gaussianBlur");
    run(&mut doc, "mask.select", json!({"clip":clip,"effect":1,"mask":0}));
    doc.model_batch(&json!({
        "origin":{"kind":"person","principal":"person:local"},
        "ops":[{"op":"command","id":"effect.remove","on":[clip],"params":{"clip":clip,"index":0}}]
    }))
    .unwrap();
    run(&mut doc, "mask.set", json!({"name":"Edited"}));
    assert_eq!(run(&mut doc, "mask.list", json!({"clip":clip}))["masks"][0]["name"], "Edited");
}

#[test]
fn mask_selection_follows_opacity_when_a_standard_effect_is_inserted() {
    let (mut doc, clip) = selected_middle_mask();
    run(&mut doc, "effect.apply", json!({"clips":[clip],"effect":"gaussianBlur"}));
    run(&mut doc, "mask.set", json!({"name":"Edited"}));
    assert_eq!(run(&mut doc, "mask.list", json!({"clip":clip}))["masks"][1]["name"], "Edited");
}

#[test]
fn mask_edits_cannot_borrow_an_index_from_another_effect() {
    let (mut doc, clip) = masked_effects("tint");
    for (command, params) in [
        ("mask.set", json!({"clip":clip,"effect":1,"name":"Unexpected"})),
        ("mask.translate", json!({"clip":clip,"effect":"tint","delta":[10,0]})),
        ("mask.remove", json!({"clip":clip,"effect":"tint"})),
    ] {
        let before = run(&mut doc, "mask.list", json!({"clip":clip}));
        assert!(doc.execute(command, params).is_err(), "{command}");
        assert_eq!(run(&mut doc, "mask.list", json!({"clip":clip})), before);
    }
    run(&mut doc, "mask.set", json!({"clip":clip,"effect":"gaussianBlur","name":"Selected"}));
    run(&mut doc, "mask.set", json!({"clip":clip,"effect":1,"mask":0,"name":"Explicit"}));
    assert_eq!(run(&mut doc, "mask.list", json!({"clip":clip}))["masks"][1]["name"], "Explicit");
    run(&mut doc, "mask.remove", json!({"clip":clip,"effect":1,"mask":0}));
    let masks = run(&mut doc, "mask.list", json!({"clip":clip}));
    assert_eq!(masks["masks"][0]["name"], "Selected");
    assert_eq!(masks["masks"][0]["selected"], true);
}

#[test]
fn mask_selection_in_older_snapshots_needs_a_valid_slot() {
    let (mut doc, clip) = selected_middle_mask();
    let mut saved = doc.editor_state();
    saved["filmState"].as_object_mut().unwrap().remove("maskOwner");
    run(&mut doc, "mask.select", json!({"none":true}));
    doc.restore_editor_state(&saved).unwrap();
    assert_eq!(doc.editor_state()["filmState"]["selectedMask"], saved["filmState"]["selectedMask"]);
    for index in [2, 1] {
        run(&mut doc, "mask.remove", json!({"clip":clip,"effect":"opacity","mask":index}));
    }
    doc.restore_editor_state(&saved).unwrap();
    assert!(doc.editor_state()["filmState"]["selectedMask"].is_null());
}

fn window_blurs() -> (FilmDocument, u64) {
    let Fixture { mut doc, red, .. } = fixture();
    for (index, width) in [(0, 7.0), (1, 33.0)] {
        run(&mut doc, "effect.apply", json!({"clips":[red],"effect":"gaussianBlur"}));
        run(&mut doc, "effect.setParam", json!({"clip":red,"effect":index,"param":"blurriness","value":width}));
        run(&mut doc, "mask.add", json!({"clip":red,"effect":index,"shape":"ellipse","center":[40,60],"size":[20,20]}));
        run(&mut doc, "mask.set", json!({"name":"Window"}));
    }
    run(&mut doc, "mask.select", json!({"clip":red,"effect":0,"mask":0}));
    (doc, red)
}

#[test]
fn mask_selection_follows_the_blur_with_its_own_settings_when_masks_match() {
    for source in ["editor", "script", "batch"] {
        let (mut doc, clip) = window_blurs();
        let params = json!({"clip":clip,"index":0,"to":1});
        match source {
            "editor" => {
                run(&mut doc, "effect.move", params);
                assert_eq!(doc.editor_state()["filmState"]["selectedMask"]["effect"], 1);
                assert!(doc.undo().unwrap().0);
                assert_eq!(doc.editor_state()["filmState"]["selectedMask"]["effect"], 0);
                run(&mut doc, "edit.redo", json!({}));
            }
            "script" => {
                doc.execute_as("effect.move", params, &Origin::system("script")).unwrap();
            }
            _ => {
                doc.model_batch(&json!({
                    "origin":{"kind":"person","principal":"person:local"},
                    "ops":[{"op":"command","id":"effect.move","on":[clip],"params":params}]
                }))
                .unwrap();
            }
        }
        run(&mut doc, "mask.set", json!({"name":"Edited"}));
        let masks = run(&mut doc, "mask.list", json!({"clip":clip}));
        let effects = &doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["effects"];
        assert_eq!(effects[1]["params"]["blurriness"]["value"], 7.0);
        assert_eq!(masks["masks"][0]["name"], "Window", "{source}");
        assert_eq!(masks["masks"][1]["name"], "Edited", "{source}");
    }
}

#[test]
fn mask_selection_survives_only_if_its_blur_survives() {
    for removed in [0, 1] {
        let (mut doc, clip) = window_blurs();
        run(&mut doc, "mask.select", json!({"clip":clip,"effect":1,"mask":0}));
        run(&mut doc, "effect.remove", json!({"clip":clip,"index":removed}));
        let selected = &doc.editor_state()["filmState"]["selectedMask"];
        if removed == 1 {
            assert!(selected.is_null());
        } else {
            assert_eq!(selected["effect"], 0);
            assert!(doc.undo().unwrap().0);
            assert_eq!(doc.editor_state()["filmState"]["selectedMask"]["effect"], 1);
        }
    }
}

#[test]
fn mask_selection_stays_put_when_a_parameter_edit_makes_blurs_identical() {
    for (index, width) in [(0, 33.0), (1, 7.0)] {
        let (mut doc, clip) = window_blurs();
        let params = json!({"clip":clip,"effect":index,"param":"blurriness","value":width});
        doc.execute_as("effect.setParam", params, &Origin::system("script")).unwrap();
        let effects = &doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["effects"];
        assert_eq!(effects[0]["params"]["blurriness"]["value"], effects[1]["params"]["blurriness"]["value"]);
        assert_eq!(doc.editor_state()["filmState"]["selectedMask"]["effect"], 0);
        assert!(doc.undo().unwrap().0);
        assert_eq!(doc.editor_state()["filmState"]["selectedMask"]["effect"], 0);
    }
}

#[test]
fn mask_selection_clears_after_deletion_when_the_blurs_cannot_be_distinguished() {
    for older in [true, false] {
        let (mut doc, clip) = window_blurs();
        if !older {
            run(&mut doc, "effect.setParam", json!({"clip":clip,"effect":1,"param":"blurriness","value":7.0}));
        }
        let mut saved = doc.editor_state();
        if older {
            saved["filmState"]["maskOwner"].as_object_mut().unwrap().remove("variants");
        }
        run(&mut doc, "effect.remove", json!({"clip":clip,"index":1}));
        doc.restore_editor_state(&saved).unwrap();
        assert!(doc.editor_state()["filmState"]["selectedMask"].is_null());
    }
}

// Replace the first blur without changing the number of effects. The surviving
// blur slides into the removed one's slot, even if all the masks still match.
fn replace_first_blur(doc: &mut FilmDocument, clip: u64, name: &str) {
    run(doc, "effect.remove", json!({"clip":clip,"index":0}));
    run(doc, "effect.apply", json!({"clips":[clip],"effect":"gaussianBlur"}));
    run(doc, "effect.setParam", json!({"clip":clip,"effect":1,"param":"blurriness","value":80.0}));
    run(doc, "mask.add", json!({"clip":clip,"effect":1,"shape":"ellipse","center":[40,60],"size":[20,20]}));
    run(doc, "mask.set", json!({"name":name}));
}

#[test]
fn mask_restore_drops_the_removed_blur_even_if_a_matching_blur_was_added() {
    for name in ["Window", "New"] {
        let (mut doc, clip) = window_blurs();
        let saved = doc.editor_state();
        replace_first_blur(&mut doc, clip, name);
        doc.restore_editor_state(&saved).unwrap();
        assert!(doc.editor_state()["filmState"]["selectedMask"].is_null());
        assert!(doc.execute("mask.set", json!({"name":"Unexpected"})).is_err());
        let masks = run(&mut doc, "mask.list", json!({"clip":clip}));
        assert_eq!(masks["masks"][0]["name"], "Window");
        assert_eq!(masks["masks"][1]["name"], name);
    }
}

#[test]
fn mask_restore_follows_the_unique_surviving_blur_after_a_replacement() {
    for name in ["Window", "New"] {
        let (mut doc, clip) = window_blurs();
        run(&mut doc, "mask.select", json!({"clip":clip,"effect":1,"mask":0}));
        let saved = doc.editor_state();
        replace_first_blur(&mut doc, clip, name);
        doc.restore_editor_state(&saved).unwrap();
        run(&mut doc, "mask.set", json!({"name":"Edited"}));
        let masks = run(&mut doc, "mask.list", json!({"clip":clip}));
        assert_eq!(masks["masks"][0]["name"], "Edited");
        assert_eq!(masks["masks"][1]["name"], name);
    }
}

#[test]
fn mask_restore_after_a_move_and_edit_requires_an_identifiable_blur() {
    for edited in [0, 1] {
        let (mut doc, clip) = window_blurs();
        let saved = doc.editor_state();
        run(&mut doc, "effect.move", json!({"clip":clip,"index":0,"to":1}));
        run(&mut doc, "effect.setParam", json!({"clip":clip,"effect":edited,"param":"blurriness","value":80.0}));
        doc.restore_editor_state(&saved).unwrap();
        if edited == 0 {
            // The selected blur moved intact, and only the other blur changed.
            assert_eq!(doc.editor_state()["filmState"]["selectedMask"]["effect"], 1);
        } else {
            // The same snapshot would result from removing the selected blur and adding one.
            assert!(doc.editor_state()["filmState"]["selectedMask"].is_null());
        }
    }
}

#[test]
fn mask_reread_rejects_a_replaced_blur_and_its_displaced_sibling() {
    for selected in [0, 1] {
        let (mut live, clip) = window_blurs();
        run(&mut live, "mask.select", json!({"clip":clip,"effect":selected,"mask":0}));
        live.mark_saved();
        let saved = live.editor_state();
        let mut fresh = FilmDocument::open("Edit.kfilm", &live.save(None).unwrap()).unwrap();
        run(&mut fresh, "sequence.open", json!({"id":editor(&live).0}));
        replace_first_blur(&mut fresh, clip, "Window");
        fresh.carry_kdm_state_objects(&live).unwrap();
        assert!(fresh.restore_editor_state(&saved).is_err());
        assert_eq!(live.editor_state(), saved);
    }
}

#[test]
fn mask_reread_distinguishes_a_blur_reorder_from_a_parameter_edit() {
    let (mut live, clip) = window_blurs();
    live.mark_saved();
    let saved = live.editor_state();
    let bytes = live.save(None).unwrap();
    for (command, params, allowed) in [
        ("effect.move", json!({"clip":clip,"index":0,"to":1}), false),
        ("effect.setParam", json!({"clip":clip,"effect":0,"param":"blurriness","value":33.0}), true),
        ("effect.remove", json!({"clip":clip,"index":1}), true),
    ] {
        let mut fresh = FilmDocument::open("Edit.kfilm", &bytes).unwrap();
        run(&mut fresh, "sequence.open", json!({"id":editor(&live).0}));
        run(&mut fresh, command, params);
        fresh.carry_kdm_state_objects(&live).unwrap();
        assert_eq!(fresh.restore_editor_state(&saved).is_ok(), allowed, "{command}");
    }
}

fn pinned_title() -> (FilmDocument, Value) {
    let mut doc = FilmDocument::create("Edit.kfilm", 320, 180).unwrap();
    let clip = run(&mut doc, "graphics.newText", json!({"text":"A","newClip":true}))["clip"].clone();
    for text in ["B", "C"] {
        run(&mut doc, "graphics.newText", json!({"clip":clip,"text":text}));
    }
    run(&mut doc, "graphics.pin", json!({"clip":clip,"layer":0,"to":"frame"}));
    (doc, clip)
}

#[test]
fn temporary_graphic_reorder_keeps_the_original_layer_for_the_next_edit() {
    let (mut doc, clip) = pinned_title();
    run(&mut doc, "graphics.selectLayer", json!({"clip":clip,"layers":[0]}));
    let uid = run(&mut doc, "graphics.list", json!({"clip":clip}))["layers"][0]["uid"].clone();
    assert_ne!(uid, 0);
    doc.execute_as("graphics.bringToFront", json!({"clip":clip,"layer":0}), &Origin::system("script")).unwrap();
    run(&mut doc, "graphics.setText", json!({"text":"Edited"}));
    let layers = run(&mut doc, "graphics.list", json!({"clip":clip}));
    assert_eq!(layers["layers"][2]["uid"], uid);
    assert_eq!(layers["layers"][2]["text"], "Edited", "the selected layer moved to the front");
    assert_eq!(layers["layers"][0]["text"], "B");
}

#[test]
fn temporary_graphic_reorder_tracks_a_multi_selection_when_a_sibling_moves() {
    let (mut doc, clip) = pinned_title();
    run(&mut doc, "graphics.selectLayer", json!({"clip":clip,"layers":[2,1]}));
    doc.execute_as("graphics.bringToFront", json!({"clip":clip,"layer":0}), &Origin::system("script")).unwrap();
    assert_eq!(doc.editor_state()["filmState"]["graphicLayers"], json!([1, 0]));
    doc.execute_as("graphics.deleteLayer", json!({"clip":clip,"layer":0}), &Origin::system("script")).unwrap();
    assert_eq!(doc.editor_state()["filmState"]["graphicLayers"], json!([0]));
}

#[test]
fn temporary_graphic_batch_preserves_the_layer_when_a_sibling_moves() {
    let (mut doc, clip) = pinned_title();
    run(&mut doc, "graphics.selectLayer", json!({"clip":clip,"layers":[1]}));
    doc.model_batch(&json!({
        "origin":{"kind":"person","principal":"person:local"},
        "ops":[{"op":"command","id":"graphics.bringToFront","on":[clip],"params":{"layer":0}}]
    }))
    .unwrap();
    run(&mut doc, "graphics.setText", json!({"text":"Edited"}));
    let layers = run(&mut doc, "graphics.list", json!({"clip":clip}));
    assert_eq!(layers["layers"][0]["text"], "Edited");
    assert_eq!(layers["layers"][1]["text"], "C");
}

#[test]
fn graphic_history_undo_batch_keeps_the_next_edit_on_the_same_layer() {
    let (mut doc, clip) = pinned_title();
    run(&mut doc, "graphics.selectLayer", json!({"clip":clip,"layers":[1]}));
    doc.model_batch(&json!({
        "origin":{"kind":"person","principal":"person:local"},
        "ops":[{"op":"command","id":"graphics.bringToFront","on":[clip],"params":{"layer":0}}]
    }))
    .unwrap();
    assert_eq!(doc.editor_state()["filmState"]["graphicLayers"], json!([0]));
    assert!(doc.undo().unwrap().0);
    run(&mut doc, "graphics.setText", json!({"text":"Edited"}));
    let layers = run(&mut doc, "graphics.list", json!({"clip":clip}));
    assert_eq!(layers["layers"][1]["text"], "Edited", "B moved back to its original position");
    assert_eq!(layers["layers"][0]["text"], "A");
}

#[test]
fn graphic_history_commands_follow_the_same_layer_as_the_host_methods() {
    let (mut doc, clip) = pinned_title();
    run(&mut doc, "graphics.bringToFront", json!({"clip":clip,"layer":0}));
    run(&mut doc, "edit.undo", json!({}));
    let after_undo = doc.editor_state()["filmState"]["graphicLayers"].clone();
    run(&mut doc, "graphics.selectLayer", json!({"clip":clip,"layers":[1]}));
    doc.execute_as("edit.redo", json!({}), &Origin::person("person:local")).unwrap();
    let after_redo = doc.editor_state()["filmState"]["graphicLayers"].clone();
    assert_eq!((after_undo, after_redo), (json!([0]), json!([0])), "undo follows A, redo follows B");
}

#[test]
fn graphic_history_redo_keeps_the_current_selection_in_order() {
    let (mut doc, clip) = pinned_title();
    run(&mut doc, "graphics.bringToFront", json!({"clip":clip,"layer":0}));
    assert!(doc.undo().unwrap().0);
    run(&mut doc, "graphics.selectLayer", json!({"clip":clip,"layers":[2,1]}));
    assert!(doc.redo().unwrap().0);
    assert_eq!(doc.editor_state()["filmState"]["graphicLayers"], json!([1, 0]), "C and B moved down one slot");
}

#[test]
fn graphic_history_redo_drops_only_the_deleted_layer() {
    let (mut doc, clip) = pinned_title();
    run(&mut doc, "graphics.deleteLayer", json!({"clip":clip,"layer":1}));
    assert!(doc.undo().unwrap().0);
    run(&mut doc, "graphics.selectLayer", json!({"clip":clip,"layers":[1,2]}));
    assert!(doc.redo().unwrap().0);
    assert_eq!(doc.editor_state()["filmState"]["graphicLayers"], json!([1]));
    run(&mut doc, "graphics.setText", json!({"text":"Edited"}));
    assert_eq!(run(&mut doc, "graphics.list", json!({"clip":clip}))["layers"][1]["text"], "Edited");
}

#[test]
fn graphic_history_undo_drops_missing_positions_without_ids() {
    let mut doc = FilmDocument::create("Edit.kfilm", 320, 180).unwrap();
    let clip = run(&mut doc, "graphics.newText", json!({"text":"Back","newClip":true}))["clip"].clone();
    run(&mut doc, "graphics.newText", json!({"clip":clip,"text":"Front"}));
    run(&mut doc, "graphics.selectLayer", json!({"clip":clip,"layers":[1,0]}));
    assert!(doc.undo().unwrap().0);
    assert_eq!(doc.editor_state()["filmState"]["graphicLayers"], json!([0]));
}

#[test]
fn graphic_history_undo_does_not_pass_a_selection_to_the_title_below() {
    let (mut doc, clip) = pinned_title();
    run(&mut doc, "graphics.newText", json!({"text":"Overlay","newClip":true}));
    assert!(doc.undo().unwrap().0);
    assert_eq!(doc.editor_state()["filmState"]["graphicLayers"], json!([]));
    run(&mut doc, "graphics.setText", json!({"text":"Edited"}));
    let layers = run(&mut doc, "graphics.list", json!({"clip":clip}));
    assert_eq!(layers["layers"][0]["text"], "A");
    assert_eq!(layers["layers"][2]["text"], "Edited", "the front layer is used when none is selected");
}

#[test]
fn temporary_graphic_deletion_drops_only_the_removed_layer() {
    let (mut doc, clip) = pinned_title();
    run(&mut doc, "graphics.selectLayer", json!({"clip":clip,"layers":[1,2]}));
    doc.execute_as("graphics.deleteLayer", json!({"clip":clip,"layer":1}), &Origin::system("script")).unwrap();
    assert_eq!(doc.editor_state()["filmState"]["graphicLayers"], json!([1]));
}

#[test]
fn temporary_graphic_without_uids_retains_only_valid_positions_and_accepts_older_snapshots() {
    let mut doc = FilmDocument::create("Edit.kfilm", 320, 180).unwrap();
    let clip = run(&mut doc, "graphics.newText", json!({"text":"Back","newClip":true}))["clip"].clone();
    run(&mut doc, "graphics.newText", json!({"clip":clip,"text":"Front"}));
    assert_eq!(run(&mut doc, "graphics.list", json!({"clip":clip}))["layers"][1]["uid"], 0);
    run(&mut doc, "graphics.selectLayer", json!({"clip":clip,"layers":[1]}));
    let mut previous = doc.editor_state();
    previous["filmState"].as_object_mut().unwrap().remove("graphicLayerUids");
    run(&mut doc, "graphics.selectLayer", json!({"clip":clip,"layers":[0]}));
    doc.restore_editor_state(&previous).unwrap();
    assert_eq!(doc.editor_state()["filmState"]["graphicLayers"], json!([1]));
    doc.execute_as("graphics.setText", json!({"clip":clip,"layer":0,"text":"Edited"}), &Origin::system("script")).unwrap();
    assert_eq!(doc.editor_state()["filmState"]["graphicLayers"], json!([1]));
    doc.execute_as("graphics.deleteLayer", json!({"clip":clip,"layer":1}), &Origin::system("script")).unwrap();
    assert_eq!(doc.editor_state()["filmState"]["graphicLayers"], json!([]));
}

/// `at.time` is seconds from the sequence's start; the playhead goes to the start of the frame
/// showing that time (23.976 fps: 3.5 s is frame 83).
#[test]
fn a_time_is_seconds_on_the_sequences_frames() {
    let mut doc = FilmDocument::create("Edit.kfilm", 320, 180).unwrap();
    let matte = run(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": "#FF0000"}, "duration": 1270080000000_i64 }))["item"].clone();
    run(&mut doc, "timeline.place", json!({ "item": matte, "track": "V1", "time": 0 }));
    doc.set_context(&context(&[], None, Some(3.5))).unwrap();
    let rate = kition_film_engine::time::FrameRate::new(24_000, 1_001);
    assert_eq!(doc.inspect().unwrap()["playhead"], json!(rate.tick_of(83).0));
    assert_eq!(kition_film_engine::context::playhead_at(3.5, rate), rate.tick_of(83));
}

/// Razor given its track and time in its parameters (the agent's form) cuts at that time, and the
/// playhead is where it was after the run.
#[test]
fn razor_at_a_time_leaves_the_playhead() {
    let mut f = fixture();
    let saved = f.doc.editor_state();
    let v1_track = track_id(&f.doc, f.main, "V1");
    let cut = agent(&mut f.doc, "timeline.razor", json!({ "id": v1_track, "time": SECOND * 7 / 2 })).unwrap();
    f.doc.restore_editor_state(&saved).unwrap();
    assert_eq!(cut["ids"].as_array().map(Vec::len), Some(1), "one cut: {cut}");
    let clips = v1(&f.doc);
    assert_eq!(clips.iter().map(|(_, start, _)| *start).collect::<Vec<_>>(), [0, 2 * SECOND, SECOND * 7 / 2], "{clips:?}");
    assert_eq!(editor(&f.doc), (json!(f.main), json!(SECOND), json!([f.red])));
}

/// Two steps at two times in one run: a marker at each, and the playhead where it was.
#[test]
fn two_steps_at_two_times() {
    let mut f = fixture();
    let saved = f.doc.editor_state();
    for time in [SECOND / 2, 3 * SECOND] {
        agent(&mut f.doc, "marker.add", json!({ "sequence": format!("sequence:{}", f.main), "start": time })).unwrap();
    }
    f.doc.restore_editor_state(&saved).unwrap();
    let markers: Vec<i64> =
        f.doc.inspect().unwrap()["sequence"]["markers"].as_array().unwrap().iter().map(|m| m["start"].as_i64().unwrap()).collect();
    assert_eq!(markers, [SECOND / 2, 3 * SECOND]);
    assert_eq!(editor(&f.doc), (json!(f.main), json!(SECOND), json!([f.red])));
}

/// A step naming a track of another sequence acts there; the open sequence is still Main after
/// the run, and Main is untouched.
#[test]
fn a_step_in_another_sequence_leaves_the_open_one() {
    let mut f = fixture();
    let saved = f.doc.editor_state();
    let main_before = v1(&f.doc);
    let other_v1 = track_id(&f.doc, f.other, "V1");
    agent(&mut f.doc, "timeline.razor", json!({ "id": other_v1, "time": SECOND })).unwrap();
    f.doc.restore_editor_state(&saved).unwrap();
    assert_eq!(editor(&f.doc), (json!(f.main), json!(SECOND), json!([f.red])));
    assert_eq!(v1(&f.doc), main_before, "Main is untouched");
    run(&mut f.doc, "sequence.open", json!({ "id": f.other }));
    let other: Vec<i64> = v1(&f.doc).iter().map(|(_, start, _)| *start).collect();
    assert_eq!(other, [0, SECOND], "Other's green matte is cut at 1 s");
}

/// An agent's move of a clip by one frame (the agent's form of Nudge Clip Selection Right, which
/// acts on the person's selection) acts on the id it names, not on the selection.
#[test]
fn a_selection_command_acts_on_the_ids_given() {
    let mut f = fixture();
    // Room after the blue clip, so it can move.
    let saved = f.doc.editor_state();
    agent(&mut f.doc, "timeline.move", json!({ "moves": [{ "id": format!("clip:{}", f.blue), "start": 2 * SECOND + SECOND / 24 }] })).unwrap();
    f.doc.restore_editor_state(&saved).unwrap();
    let clips = v1(&f.doc);
    let frame = SECOND / 24;
    assert_eq!(clips.iter().find(|(clip, ..)| *clip == f.blue).map(|(_, start, _)| *start), Some(2 * SECOND + frame), "{clips:?}");
    assert_eq!(clips.iter().find(|(clip, ..)| *clip == f.red).map(|(_, start, _)| *start), Some(0), "the person's selection is not what moved");
    assert_eq!(editor(&f.doc), (json!(f.main), json!(SECOND), json!([f.red])));
}

/// What a call names that the project lacks, or a time outside the sequence, is refused with what
/// is valid, and nothing changes.
#[test]
fn unknown_ids_and_times_out_of_range_are_refused() {
    let mut f = fixture();
    let before = f.doc.editor_state();
    let refused = |doc: &mut FilmDocument, context: CallContext| doc.set_context(&context).unwrap_err();
    let unknown = refused(&mut f.doc, context(&[9_999], None, None));
    assert!(unknown.contains("9999") && unknown.contains("film_inspect"), "{unknown}");
    let elsewhere = refused(&mut f.doc, context(&[f.green], None, None));
    assert!(elsewhere.contains(&format!("\"sequence\": {}", f.other)), "a clip of another sequence says which: {elsewhere}");
    let late = refused(&mut f.doc, context(&[], None, Some(9.0)));
    assert!(late.contains("from 0 to 4 s"), "{late}");
    let sequence = refused(&mut f.doc, context(&[], Some(9_999), None));
    assert!(sequence.contains(&format!("{} (\"Main\")", f.main)) && sequence.contains(&format!("{} (\"Other\")", f.other)), "{sequence}");
    for part in [json!({ "slide": 1 }), json!({ "sequence": "Main" }), json!({ "sequence": 1, "slide": 1 })] {
        let wrong = f.doc.set_context(&CallContext { part: Some(part.clone()), ..CallContext::default() }).unwrap_err();
        assert!(wrong.contains("{\"sequence\": id}"), "{part}: {wrong}");
    }
    // All or nothing: a good part with a bad clip changes nothing either.
    refused(&mut f.doc, context(&[9_999], Some(f.other), Some(1.0)));
    assert_eq!(f.doc.editor_state(), before);
}

/// An agent's command given its clips, item or time leaves the open sequence, the playhead and the
/// selection as they were; moving them (the selection, the playhead, the open sequence) is the
/// editor's, and an agent's call of those commands is refused, naming what to do instead, with the
/// editor and the project as they were.
#[test]
fn an_agent_command_leaves_the_editor_and_moving_the_editor_is_refused_for_an_agent() {
    let mut f = fixture();
    let blue_item = f.doc.inspect().unwrap()["sequence"]["video"][0]["items"][1]["item"].as_u64().unwrap();
    let v2 = track_id(&f.doc, f.main, "V2");
    // Placing selects the clips it made, for a person.
    agent(&mut f.doc, "timeline.place", json!({ "item": format!("item:{blue_item}"), "track": v2, "start": 0 })).unwrap();
    assert_eq!(editor(&f.doc), (json!(f.main), json!(SECOND), json!([f.red])), "timeline.place moved the editor");
    // Navigation is the editor's (kit.json agent.editorOnly).
    let before = (editor(&f.doc), f.doc.revision(), f.doc.dirty(), v1(&f.doc));
    for (command, params) in [
        ("timeline.select", json!({ "clips": [f.red] })),
        ("playhead.set", json!({ "time": 762048000000_i64 })),
        ("sequence.open", json!({ "id": f.other })),
    ] {
        let refused = agent(&mut f.doc, command, params).unwrap_err();
        assert!(refused.contains("is the editor's, not an agent's command") && refused.contains("use nothing"), "{command}: {refused}");
    }
    assert_eq!((editor(&f.doc), f.doc.revision(), f.doc.dirty(), v1(&f.doc)), before, "a refused call changes nothing");
}

/// What each command declares: `targets` where kition-sdk's `check_targets` takes the parameter,
/// and `reads` for the commands that default to the playhead or act on the selection.
#[test]
fn commands_declare_what_they_act_on_and_read() {
    let doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let commands = doc.commands();
    let find = |id: &str| commands.iter().find(|command| command.id == id).unwrap_or_else(|| panic!("no {id}"));
    for command in &commands {
        if let Some(name) = command.targets {
            kition_kit::schema::check_targets(command.schema.as_ref().unwrap(), name).unwrap_or_else(|error| panic!("{}: {error}", command.id));
        }
    }
    assert_eq!(find("timeline.razor").reads, [EditorState::Part, EditorState::Time, EditorState::Mode]);
    assert!(find("timeline.nudgeRight").reads.contains(&EditorState::Selection));
    assert_eq!(find("timeline.select").targets, Some("clips"));
    assert_eq!(find("clip.enable").targets, Some("clips"));
    assert!(find("file.render").reads.is_empty() && find("file.render").targets.is_none(), "the preview names its view");
}
