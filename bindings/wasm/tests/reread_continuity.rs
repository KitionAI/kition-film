//! The reread hook keeps the live KDM state, histories, and exact observed editor identities.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use kition_film_kit::FilmDocument;
use kition_kit::{KitDocument, kdm::Origin};
use serde_json::{Value, json};

fn fixture() -> (FilmDocument, Vec<Value>) {
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let item = doc.execute("item.newColorMatte", json!({"duration":254016000000_i64})).unwrap()["item"].clone();
    let clips = (0..2)
        .map(|time| {
            doc.execute("timeline.place", json!({"item":item,"track":"V1","time":i64::from(time) * 254_016_000_000})).unwrap()["clips"][0].clone()
        })
        .collect();
    (doc, clips)
}

#[test]
fn file_difference_retains_agent_undo_and_the_colleagues_other_clip() {
    let (mut live, clips) = fixture();
    let original = live.inspect().unwrap()["sequence"]["video"][0]["items"][0]["name"].clone();
    live.execute_as("clip.set", json!({"ids":[format!("clip:{}", clips[0])],"name":"Agent"}), &Origin::agent("agent:test")).unwrap();
    live.mark_saved();
    let editor = live.editor_state();
    let mut fresh = FilmDocument::open("Edit.kfilm", &live.save(None).unwrap()).unwrap();
    fresh.execute("clip.rename", json!({"clip":clips[1],"name":"Colleague"})).unwrap();
    fresh.carry_kdm_state_objects(&live).unwrap();
    fresh.restore_editor_state(&editor).unwrap();
    assert!(live.reconcile_reread(&fresh).unwrap());
    assert_eq!(live.editor_state(), editor);
    live.execute_as("edit.undo", json!({}), &Origin::agent("agent:test")).unwrap();
    let q = live.inspect().unwrap();
    assert_eq!(q["sequence"]["video"][0]["items"][0]["name"], original);
    assert_eq!(q["sequence"]["video"][0]["items"][1]["name"], "Colleague");
    assert_eq!(live.kdm_resets(), 0);
}

#[test]
fn deleted_selection_refuses_restoration_and_keeps_the_live_document() {
    let (mut live, clips) = fixture();
    live.execute("timeline.select", json!({"clips":[clips[0]]})).unwrap();
    live.mark_saved();
    let saved = live.editor_state();
    let bytes = live.save(None).unwrap();
    let mut fresh = FilmDocument::open("Edit.kfilm", &bytes).unwrap();
    fresh.execute("edit.delete", json!({"clips":[clips[0]]})).unwrap();
    fresh.carry_kdm_state_objects(&live).unwrap();
    assert!(fresh.restore_editor_state(&saved).unwrap_err().contains("deleted selected target"));
    assert_eq!(live.save(None).unwrap(), bytes);
    assert_eq!(live.editor_state(), saved);
}

#[test]
fn planning_fork_keeps_kdm_state_identity_and_isolates_writes() {
    let (mut live, _) = fixture();
    let _ = live.snapshot().unwrap();
    let bytes = live.save(None).unwrap();
    let mut fork = live.fork_for_premises().unwrap();
    assert_eq!(fork.doc_id(), live.doc_id());
    fork.execute("bin.add", json!({"name":"Scratch only"})).unwrap();
    assert_eq!(live.save(None).unwrap(), bytes);
    assert_ne!(fork.save(None).unwrap(), bytes);
}

/// The file wins with all it holds: the comments someone else wrote and the entries another build
/// put in it are the reread document's, and its next save writes them back.
#[test]
fn a_reread_takes_the_files_comments_and_entries() {
    let (mut live, clips) = fixture();
    let comment = |body: &str, clip: &Value| json!({"anchor":{"ids":[format!("clip:{clip}")]},"body":body,"author":"user:ann"});
    live.execute("comment.add", comment("Mine", &clips[0])).unwrap();
    live.mark_saved();
    let mut other = FilmDocument::open("Edit.kfilm", &live.save(None).unwrap()).unwrap();
    let mine = other.execute("comment.list", json!({})).unwrap()["threads"][0]["id"].clone();
    other.execute("comment.delete", json!({"id":mine})).unwrap();
    other.execute("clip.rename", json!({"clip":clips[1],"name":"Colleague"})).unwrap();
    let item = other.inspect().unwrap()["sequence"]["video"][0]["items"][0]["item"].clone();
    let added = other.execute("timeline.place", json!({"item":item,"track":"V1","time":5 * 254_016_000_000_i64})).unwrap()["clips"][0].clone();
    other.execute("comment.add", comment("On your second clip", &clips[1])).unwrap();
    other.execute("comment.add", comment("On the clip I added", &added)).unwrap();
    let mut parts = kition_film_format::container::read(&other.save(None).unwrap()).unwrap();
    parts.extra.push(("later/notes.json".into(), b"{}".to_vec()));
    let mut fresh = FilmDocument::open("Edit.kfilm", &kition_film_format::container::write(&parts).unwrap()).unwrap();
    fresh.carry_kdm_state_objects(&live).unwrap();
    assert!(live.reconcile_reread(&fresh).unwrap());
    assert!(!live.dirty());
    live.execute("clip.rename", json!({"clip":clips[0],"name":"Mine"})).unwrap();
    let saved = live.save(None).unwrap();
    let extra = kition_film_format::container::read(&saved).unwrap().extra;
    assert_eq!(extra, [("later/notes.json".to_owned(), b"{}".to_vec())]);
    for doc in [&mut live, &mut FilmDocument::open("Edit.kfilm", &saved).unwrap()] {
        let listed = doc.execute("comment.list", json!({})).unwrap();
        let mut threads: Vec<(String, Value)> = listed["threads"]
            .as_array()
            .unwrap()
            .iter()
            .map(|thread| (thread["comments"][0]["body"].as_str().unwrap().to_owned(), thread["clip"].clone()))
            .collect();
        threads.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(threads, [("On the clip I added".to_owned(), added.clone()), ("On your second clip".to_owned(), clips[1].clone())]);
    }
}

/// A file that is another document now is not taken into the session as this one's.
#[test]
fn a_reread_of_another_document_is_declined() {
    let (mut live, _) = fixture();
    live.mark_saved();
    let before = live.save(None).unwrap();
    let fresh = FilmDocument::open("Edit.kfilm", &fixture().0.save(None).unwrap()).unwrap();
    assert!(!live.reconcile_reread(&fresh).unwrap());
    assert_eq!(live.save(None).unwrap(), before);
}

#[test]
fn tab_context_reread_keeps_only_the_targets_still_in_the_tab_after_nesting() {
    for target in ["selection", "trim", "mask"] {
        let (mut live, clips) = fixture();
        match target {
            "trim" => live.execute("trim.selectEditPoint", json!({"clip":clips[0],"edge":"out"})).unwrap(),
            "mask" => live.execute("mask.add", json!({"clip":clips[0],"shape":"ellipse","center":[32,18],"size":[30,20]})).unwrap(),
            _ => live.execute("timeline.select", json!({"clips":clips})).unwrap(),
        };
        live.mark_saved();
        let saved = live.editor_state();
        let state = &saved["filmState"];
        match target {
            "trim" => assert_eq!(state["editPoints"][0]["clip"], clips[0]),
            "mask" => assert_eq!(state["selectedMask"]["clip"], clips[0]),
            _ => assert_eq!(state["selection"], json!(clips)),
        }
        let bytes = live.save(None).unwrap();
        let mut fresh = FilmDocument::open("Edit.kfilm", &bytes).unwrap();
        fresh.execute("timeline.select", json!({"clips":[clips[0]]})).unwrap();
        fresh.execute("clip.nest", json!({"name":"Nested elsewhere"})).unwrap();
        fresh.carry_kdm_state_objects(&live).unwrap();
        // The same file-wide ID can still be named by clip.set. It cannot be
        // selected in its old tab, and the new nest must not take its place.
        fresh.restore_editor_state(&saved).unwrap();
        let check = |editor: Value| {
            assert_eq!(editor["part"], saved["part"]);
            let restored = &editor["filmState"];
            assert_eq!(restored["openSequences"], state["openSequences"]);
            let kept: Vec<_> = state["selection"].as_array().unwrap().iter().filter(|id| **id != clips[0]).collect();
            assert_eq!(restored["selection"], json!(kept));
            assert_eq!(restored["editPoints"], json!([]));
            assert!(restored["trimShift"].is_null());
            assert!(restored["selectedMask"].is_null());
        };
        check(fresh.editor_state());
        assert_eq!(live.save(None).unwrap(), bytes);
        assert_eq!(live.editor_state(), saved);
        assert!(live.reconcile_reread(&fresh).unwrap());
        check(live.editor_state());
    }
}

#[test]
fn tab_context_reread_refuses_a_missing_mask_on_a_surviving_clip() {
    let (mut live, clips) = fixture();
    live.execute("mask.add", json!({"clip":clips[0],"shape":"ellipse","center":[32,18],"size":[30,20]})).unwrap();
    live.mark_saved();
    let saved = live.editor_state();
    assert!(saved["filmState"]["selectedMask"].is_object());
    let bytes = live.save(None).unwrap();
    let mut fresh = FilmDocument::open("Edit.kfilm", &bytes).unwrap();
    fresh.execute("mask.remove", json!({"clip":clips[0],"mask":0})).unwrap();
    fresh.carry_kdm_state_objects(&live).unwrap();
    assert!(fresh.restore_editor_state(&saved).is_err(), "a deleted mask passed as a live selection");
    assert_eq!(live.save(None).unwrap(), bytes);
    assert_eq!(live.editor_state(), saved);
}

#[test]
fn tab_context_reread_keeps_layer_indices_only_with_the_same_graphic() {
    for move_graphic in [true, false] {
        let (mut live, clips) = fixture();
        let title = live.execute("graphics.newText", json!({"text":"Title","newClip":true,"time":0})).unwrap()["clip"].clone();
        live.execute("timeline.select", json!({"clips":[title,clips[0]]})).unwrap();
        live.mark_saved();
        let saved = live.editor_state();
        assert_eq!(saved["filmState"]["graphicLayers"], json!([0]));
        let mut fresh = FilmDocument::open("Edit.kfilm", &live.save(None).unwrap()).unwrap();
        let (moved, kept) = if move_graphic { (&title, &clips[0]) } else { (&clips[0], &title) };
        fresh.execute("timeline.select", json!({"clips":[moved]})).unwrap();
        fresh.execute("clip.nest", json!({"name":"Moved elsewhere"})).unwrap();
        fresh.carry_kdm_state_objects(&live).unwrap();
        fresh.restore_editor_state(&saved).unwrap();
        assert!(live.reconcile_reread(&fresh).unwrap());
        for editor in [fresh.editor_state(), live.editor_state()] {
            assert_eq!(editor["part"], saved["part"]);
            assert_eq!(editor["filmState"]["selection"], json!([kept]));
            let expected = if move_graphic { json!([]) } else { json!([0]) };
            assert_eq!(editor["filmState"]["graphicLayers"], expected, "move_graphic={move_graphic}");
        }
    }
}

#[test]
fn tab_context_reread_never_replaces_a_selected_mask_with_its_neighbor() {
    for (command, index) in [("mask.set", 0), ("mask.remove", 1), ("mask.remove", 0)] {
        let (mut live, clips) = fixture();
        for x in [12, 46] {
            live.execute("mask.add", json!({"clip":clips[0],"shape":"ellipse","center":[x,18],"size":[10,12]})).unwrap();
        }
        live.execute("mask.select", json!({"clip":clips[0],"effect":"opacity","mask":0})).unwrap();
        live.mark_saved();
        let saved = live.editor_state();
        let bytes = live.save(None).unwrap();
        let mut fresh = FilmDocument::open("Edit.kfilm", &bytes).unwrap();
        let mut params = json!({"clip":clips[0],"effect":"opacity","mask":index});
        if command == "mask.set" {
            params["name"] = json!("Updated");
        }
        fresh.execute(command, params).unwrap();
        fresh.carry_kdm_state_objects(&live).unwrap();
        let restored = fresh.restore_editor_state(&saved);
        if index == 1 || command == "mask.set" {
            restored.unwrap();
            assert_eq!(fresh.editor_state()["filmState"]["selectedMask"], saved["filmState"]["selectedMask"]);
        } else {
            assert!(restored.is_err(), "another mask took the deleted mask's index");
        }
        assert_eq!(live.save(None).unwrap(), bytes);
        assert_eq!(live.editor_state(), saved);
    }
}

#[test]
fn tab_context_reread_never_replaces_a_selected_graphic_layer_with_its_neighbor() {
    for (command, layer) in [("graphics.setText", 0), ("graphics.deleteLayer", 1), ("graphics.bringToFront", 0), ("graphics.deleteLayer", 0)] {
        let (mut live, _) = fixture();
        let title = live.execute("graphics.newText", json!({"text":"Main","newClip":true,"time":0})).unwrap()["clip"].clone();
        live.execute("graphics.newText", json!({"clip":title,"text":"Other"})).unwrap();
        live.execute("graphics.selectLayer", json!({"clip":title,"layers":[0]})).unwrap();
        live.mark_saved();
        let saved = live.editor_state();
        assert_eq!(saved["filmState"]["graphicLayers"], json!([0]));
        let bytes = live.save(None).unwrap();
        let mut fresh = FilmDocument::open("Edit.kfilm", &bytes).unwrap();
        let mut params = json!({"clip":title,"layer":layer});
        if command == "graphics.setText" {
            params["text"] = json!("Updated");
        }
        fresh.execute(command, params).unwrap();
        fresh.carry_kdm_state_objects(&live).unwrap();
        let restored = fresh.restore_editor_state(&saved);
        if layer == 1 || command == "graphics.setText" {
            restored.unwrap();
            assert_eq!(fresh.editor_state()["filmState"]["graphicLayers"], json!([0]));
        } else {
            assert!(restored.is_err(), "{command} let another layer take the selection");
        }
        assert_eq!(live.save(None).unwrap(), bytes);
        assert_eq!(live.editor_state(), saved);
    }
}

#[test]
fn tab_context_reread_distinguishes_editing_duplicate_text_from_moving_a_layer() {
    let (mut live, _) = fixture();
    let title = live.execute("graphics.newText", json!({"text":"A","newClip":true,"time":0})).unwrap()["clip"].clone();
    for text in ["A", "B"] {
        live.execute("graphics.newText", json!({"clip":title,"text":text})).unwrap();
    }
    live.execute("graphics.selectLayer", json!({"clip":title,"layers":[0]})).unwrap();
    live.mark_saved();
    let saved = live.editor_state();
    assert_eq!(saved["filmState"]["graphicLayers"], json!([0]));
    let bytes = live.save(None).unwrap();

    // Moving the last layer to the back changes [A, A, B] to [B, A, A].
    let mut moved = FilmDocument::open("Edit.kfilm", &bytes).unwrap();
    moved.execute("graphics.sendToBack", json!({"clip":title,"layer":2})).unwrap();
    moved.carry_kdm_state_objects(&live).unwrap();
    assert!(moved.restore_editor_state(&saved).unwrap_err().contains("selected layer changed position"));

    // Typing the same text as the last layer changes only slot zero to give [B, A, B].
    let mut edited = FilmDocument::open("Edit.kfilm", &bytes).unwrap();
    edited.execute("graphics.setText", json!({"clip":title,"layer":0,"text":"B"})).unwrap();
    edited.carry_kdm_state_objects(&live).unwrap();
    edited.restore_editor_state(&saved).unwrap();
    assert_eq!(edited.editor_state()["filmState"]["graphicLayers"], json!([0]));
    assert!(live.reconcile_reread(&edited).unwrap());
    assert_eq!(live.editor_state()["filmState"]["graphicLayers"], json!([0]));
    assert_eq!(live.execute("graphics.list", json!({"clip":title})).unwrap()["layers"][0]["text"], "B");
}

#[test]
fn tab_context_reread_keeps_a_layer_selection_only_when_insertion_leaves_it_in_place() {
    let (mut live, _) = fixture();
    let title = live.execute("graphics.newText", json!({"text":"A","newClip":true,"time":0})).unwrap()["clip"].clone();
    live.execute("graphics.newText", json!({"clip":title,"text":"B"})).unwrap();
    live.execute("graphics.selectLayer", json!({"clip":title,"layers":[1]})).unwrap();
    live.mark_saved();
    let saved = live.editor_state();
    let bytes = live.save(None).unwrap();
    for insert_before in [false, true] {
        let mut fresh = FilmDocument::open("Edit.kfilm", &bytes).unwrap();
        fresh.execute("graphics.newText", json!({"clip":title,"text":"C"})).unwrap();
        if insert_before {
            fresh.execute("graphics.sendToBack", json!({"clip":title,"layer":2})).unwrap();
        }
        fresh.carry_kdm_state_objects(&live).unwrap();
        let restored = fresh.restore_editor_state(&saved);
        if insert_before {
            assert!(restored.unwrap_err().contains("selected layer changed position"));
        } else {
            restored.unwrap();
            assert_eq!(fresh.editor_state()["filmState"]["graphicLayers"], json!([1]));
        }
    }
}

#[test]
fn tab_context_reread_does_not_compare_new_selections_with_a_discarded_edit() {
    let (mut live, clips) = fixture();
    let bytes = live.save(None).unwrap();
    live.mark_saved();
    live.execute("clip.rename", json!({"clip":clips[0],"name":"Unsaved"})).unwrap();
    assert!(live.dirty());
    // The host carries the session objects but skips restoring the unsaved
    // document's editor state when the person discards it and reloads.
    let mut fresh = FilmDocument::open("Edit.kfilm", &bytes).unwrap();
    fresh.carry_kdm_state_objects(&live).unwrap();
    drop(live);
    fresh.execute("mask.add", json!({"clip":clips[0],"shape":"ellipse","center":[32,18],"size":[30,20]})).unwrap();
    let saved = fresh.editor_state();
    assert!(saved["filmState"]["selectedMask"].is_object());
    fresh.execute("mask.select", json!({"none":true})).unwrap();
    fresh.restore_editor_state(&saved).unwrap();
    assert_eq!(fresh.editor_state()["filmState"]["selectedMask"], saved["filmState"]["selectedMask"]);
}

#[test]
fn tab_context_reread_rejects_a_mask_replaced_by_its_sibling_even_at_the_same_count() {
    let (mut live, clips) = fixture();
    for x in [12, 46] {
        live.execute("mask.add", json!({"clip":clips[0],"shape":"ellipse","center":[x,18],"size":[10,12]})).unwrap();
    }
    live.execute("mask.select", json!({"clip":clips[0],"effect":"opacity","mask":0})).unwrap();
    live.mark_saved();
    let saved = live.editor_state();
    let bytes = live.save(None).unwrap();
    let mut fresh = FilmDocument::open("Edit.kfilm", &bytes).unwrap();
    fresh.execute("mask.remove", json!({"clip":clips[0],"effect":"opacity","mask":0})).unwrap();
    fresh.execute("mask.add", json!({"clip":clips[0],"shape":"ellipse","center":[25,18],"size":[12,10]})).unwrap();
    fresh.carry_kdm_state_objects(&live).unwrap();
    assert!(fresh.restore_editor_state(&saved).is_err());
    assert_eq!(live.save(None).unwrap(), bytes);
}

#[test]
fn tab_context_reread_refuses_a_mask_on_a_different_instance_of_the_same_effect() {
    let (mut live, clips) = fixture();
    for (index, x) in [(0, 12), (1, 46)] {
        live.execute("effect.apply", json!({"clips":[clips[0]],"effect":"gaussianBlur"})).unwrap();
        live.execute("mask.add", json!({"clip":clips[0],"effect":index,"shape":"ellipse","center":[x,18],"size":[10,12]})).unwrap();
    }
    live.execute("mask.select", json!({"clip":clips[0],"effect":0,"mask":0})).unwrap();
    live.mark_saved();
    let saved = live.editor_state();
    let bytes = live.save(None).unwrap();
    for index in [1, 0] {
        let mut fresh = FilmDocument::open("Edit.kfilm", &bytes).unwrap();
        fresh.execute("effect.remove", json!({"clip":clips[0],"index":index})).unwrap();
        fresh.carry_kdm_state_objects(&live).unwrap();
        let result = fresh.restore_editor_state(&saved);
        assert_eq!(result.is_ok(), index == 1, "removed effect {index}");
    }
}
