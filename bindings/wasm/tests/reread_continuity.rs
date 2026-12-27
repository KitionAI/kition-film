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
fn tab_context_reread_refuses_a_clip_moved_inside_a_nest() {
    for trim in [false, true] {
        let (mut live, clips) = fixture();
        if trim {
            live.execute("trim.selectEditPoint", json!({"clip":clips[0],"edge":"out"})).unwrap();
        } else {
            live.execute("timeline.select", json!({"clips":[clips[0]]})).unwrap();
        }
        live.mark_saved();
        let saved = live.editor_state();
        let bytes = live.save(None).unwrap();
        let mut fresh = FilmDocument::open("Edit.kfilm", &bytes).unwrap();
        fresh.execute("timeline.select", json!({"clips":[clips[0]]})).unwrap();
        fresh.execute("clip.nest", json!({"name":"Nested elsewhere"})).unwrap();
        fresh.carry_kdm_state_objects(&live).unwrap();
        assert!(fresh.restore_editor_state(&saved).is_err(), "a nested clip passed as a target of its old sequence");
        assert_eq!(live.save(None).unwrap(), bytes);
        assert_eq!(live.editor_state(), saved);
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
