//! The same ports the browser and the headless host use for ordered batches.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use kition_film_kit::FilmDocument;
use kition_kit::{KitDocument, kdm::live_port::LiveRequest};
use serde_json::{Value, json};

fn edit(doc: &mut FilmDocument, id: &str, params: Value) -> Value {
    doc.execute(id, params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn write(doc: &mut FilmDocument, request: LiveRequest) {
    request.through(|ticket| doc.import_changes(ticket), |e| e.to_owned()).unwrap();
}

fn read(doc: &mut FilmDocument, request: LiveRequest) -> Vec<u8> {
    request.through(|ticket| doc.export_changes(ticket), |e| e.to_owned()).unwrap()
}

fn reopen(doc: &mut FilmDocument, seq: u64) -> FilmDocument {
    let file = doc.save(None).unwrap();
    let snapshot = doc.snapshot().unwrap();
    let version = doc.version().unwrap();
    let mut joined = FilmDocument::open_with_kdm_state("Cut.kfilm", &file, &snapshot, &doc.blobs().unwrap()).unwrap();
    assert_eq!(joined.version().unwrap(), version);
    assert!(joined.snapshot().unwrap() == snapshot, "the saved KDM state reopens exactly");
    assert!(joined.save(None).unwrap() == file, "the saved file reopens exactly");
    assert!(!joined.dirty());
    write(&mut joined, LiveRequest::Start(seq));
    assert!(!joined.dirty(), "joining the room leaves the file clean");
    assert!(read(&mut joined, LiveRequest::Export).is_empty(), "a matching checkpoint has nothing to submit");
    joined
}

fn submit(docs: &mut [FilmDocument], writer: usize, seq: u64) {
    let batch = read(&mut docs[writer], LiveRequest::Export);
    assert!(!batch.is_empty(), "writer {writer} has an edit for server batch {seq}");
    for (i, doc) in docs.iter_mut().enumerate() {
        write(doc, if i == writer { LiveRequest::Accept(seq, batch.clone()) } else { LiveRequest::Receive(seq, batch.clone(), None) });
    }
}

fn title(doc: &mut FilmDocument, clip: &Value) -> String {
    edit(doc, "graphics.list", json!({"clip":clip}))["layers"][0]["text"].as_str().unwrap().to_owned()
}

fn project() -> (FilmDocument, Vec<Value>) {
    let mut doc = FilmDocument::create("Cut.kfilm", 128, 72).unwrap();
    // create opens the first sequence, which is also the one a cold checkpoint opens.
    let clips = (0..2)
        .map(|i| {
            edit(&mut doc, "graphics.newText", json!({"text":"T","track":i,"time":i64::from(i * 130) * 10_594_584_000_i64,"newClip":true}))["clip"]
                .clone()
        })
        .collect();
    (doc, clips)
}

fn name_track(doc: &mut FilmDocument, name: &str) {
    edit(doc, "timeline.setTrack", json!({"track":"V1","name":name}));
}

/// What is undone back to the save leaves nothing unsaved, live as alone: a failed run of an agent is
/// taken back this way, and a document that still said "unsaved" was read again without its undo steps.
// regressions/issue-failed-run-drops-undo
#[test]
fn an_edit_undone_to_the_save_leaves_nothing_unsaved() {
    for live in [false, true] {
        let (mut doc, _) = project();
        name_track(&mut doc, "First");
        // A save that reached no file is no save.
        doc.save(None).unwrap();
        assert!(doc.dirty());
        if live {
            doc = reopen(&mut doc, 0);
        } else {
            doc.mark_saved();
        }
        assert!(!doc.dirty());
        name_track(&mut doc, "Second");
        assert!(doc.dirty());
        assert!(doc.undo().unwrap().0);
        assert!(!doc.dirty(), "live {live}: undone to what was saved");
        assert!(doc.redo().unwrap().0);
        assert!(doc.dirty(), "live {live}: redone");
        edit(&mut doc, "edit.undo", json!({}));
        assert!(!doc.dirty(), "live {live}: undone by the command");
        name_track(&mut doc, "Third");
        assert!(doc.dirty(), "live {live}: edited again");
    }
}

/// The save is reached from before it and past a comment, which is in the file beside the project.
// regressions/issue-failed-run-drops-undo
#[test]
fn a_comment_and_a_step_before_the_save_count() {
    let (mut doc, _) = project();
    name_track(&mut doc, "First");
    doc.mark_saved();
    assert!(doc.undo().unwrap().0);
    assert!(doc.dirty(), "undone past the save");
    assert!(doc.redo().unwrap().0);
    assert!(!doc.dirty(), "redone to it");
    let page = format!("sequence:{}", doc.inspect().unwrap()["sequence"]["id"]);
    edit(&mut doc, "comment.add", json!({"anchor":{"page":page,"time":254_016_000_000_i64},"body":"Longer?"}));
    name_track(&mut doc, "Second");
    assert!(doc.undo().unwrap().0);
    assert!(doc.dirty(), "the comment is not in the file");
    assert!(doc.undo().unwrap().0);
    assert!(!doc.dirty());
}

/// An edit undone while a save writes it is unsaved, although the project is what was saved before: the
/// host marks a save only when nothing changed since it took the bytes, and the file holds the edit.
// regressions/issue-failed-run-drops-undo
#[test]
fn an_edit_undone_while_it_is_being_saved_is_unsaved() {
    let (mut doc, _) = project();
    // A page writes the bytes after it took them.
    doc.set_writes_later();
    doc.mark_saved();
    name_track(&mut doc, "Second");
    let taken = doc.revision();
    doc.save(None).unwrap();
    assert!(doc.undo().unwrap().0);
    assert_ne!(doc.revision(), taken, "the save is not marked");
    assert!(doc.dirty(), "the file holds the undone edit");
    // A second save that does not reach the file leaves there what the first one wrote.
    doc.save(None).unwrap();
    doc.save_dropped();
    assert!(doc.dirty(), "the file still holds the undone edit");
    // The next save writes the project as it is.
    doc.save(None).unwrap();
    doc.mark_saved();
    assert!(!doc.dirty());
}

#[test]
fn live_editing_checkpoint_titles_and_personal_undo() {
    let (mut seed, clips) = project();
    let mut docs = vec![reopen(&mut seed, 0), reopen(&mut seed, 0)];
    for (doc, text) in docs.iter_mut().zip(["AT", "TB"]) {
        edit(doc, "graphics.setText", json!({"clip":clips[0],"layer":0,"text":text}));
    }
    submit(&mut docs, 0, 1);
    submit(&mut docs, 1, 2);
    for doc in &mut docs {
        assert_eq!(title(doc, &clips[0]), "ATB");
    }
    let third = reopen(&mut docs[1], 2);
    docs.push(third);
    assert!(docs[0].undo().unwrap().0);
    submit(&mut docs, 0, 3);
    for doc in &mut docs {
        assert_eq!(title(doc, &clips[0]), "TB");
    }
    for (i, doc) in docs[..2].iter_mut().enumerate() {
        edit(doc, "clip.rename", json!({"clip":clips[i],"name":format!("cut{i}")}));
    }
    submit(&mut docs, 1, 4);
    submit(&mut docs, 0, 5);
    edit(&mut docs[0], "clip.enable", json!({"clips":clips}));
    submit(&mut docs, 0, 6);
    edit(&mut docs[1], "graphics.setText", json!({"clip":clips[1],"layer":0,"text":"peer"}));
    submit(&mut docs, 1, 7);
    assert!(docs[0].undo().unwrap().0);
    submit(&mut docs, 0, 8);
    for doc in &mut docs {
        assert_eq!(title(doc, &clips[1]), "peer");
        let view = doc.inspect().unwrap();
        let items: Vec<_> = view["sequence"]["video"].as_array().unwrap().iter().flat_map(|t| t["items"].as_array().unwrap()).collect();
        for (i, clip) in clips.iter().enumerate() {
            let item = items.iter().find(|x| x["clip"] == *clip).unwrap();
            assert_eq!(item["name"], format!("cut{i}"));
            assert_eq!(item["enabled"], true);
        }
    }
}

#[test]
fn live_editing_three_engine_soak_and_history_objects() {
    let (mut seed, clips) = project();
    let mut docs: Vec<_> = (0..3).map(|_| reopen(&mut seed, 0)).collect();
    let mut rng = 91_u32;
    let mut seq = 0;
    for round in 0..18 {
        for (i, doc) in docs.iter_mut().enumerate() {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            let clip = &clips[(rng >> 16) as usize % 2];
            let (id, p) = if rng & 4 == 0 {
                ("clip.rename", json!({"clip":clip,"name":format!("take{round}-{i}")}))
            } else {
                ("graphics.setText", json!({"clip":clip,"text":format!("title{round}-{i}"),"layer":0}))
            };
            edit(doc, id, p);
        }
        for i in 0..3 {
            let writer = (i + round) % 3;
            if seq == 0 {
                let batch = read(&mut docs[writer], LiveRequest::Export);
                let ids: Vec<Vec<String>> = serde_json::from_slice(&read(&mut seed, LiveRequest::TouchedObjects(vec![batch]))).unwrap();
                assert!(!ids[0].is_empty());
            }
            seq += 1;
            submit(&mut docs, writer, seq);
        }
    }
    let snapshot = docs[0].snapshot().unwrap();
    let bytes = docs[0].save(None).unwrap();
    for doc in &mut docs {
        assert!(doc.snapshot().unwrap() == snapshot);
        assert!(doc.save(None).unwrap() == bytes);
        reopen(doc, seq);
    }
}

#[test]
fn live_editing_remote_deletion_preserves_surviving_selection_and_playhead() {
    let (mut seed, clips) = project();
    let mut docs = vec![reopen(&mut seed, 0), reopen(&mut seed, 0)];
    edit(&mut docs[0], "timeline.select", json!({"clips":clips,"linked":false}));
    edit(&mut docs[0], "playhead.set", json!({"frame":8}));
    let before = docs[0].inspect().unwrap();
    let time = before["playhead"].as_i64().unwrap();
    assert!(time > 0);
    assert_eq!(before["sequence"]["selection"].as_array().unwrap().len(), 2);
    assert!(read(&mut docs[0], LiveRequest::Export).is_empty());
    edit(&mut docs[1], "timeline.select", json!({"clips":[clips[0]],"linked":false}));
    edit(&mut docs[1], "edit.delete", json!({"clips":[clips[0]]}));
    submit(&mut docs, 1, 1);
    let after = docs[0].inspect().unwrap();
    assert_eq!(after["sequence"]["selection"], json!([clips[1]]));
    assert_eq!(after["playhead"], time);
    assert!(!docs[0].undo().unwrap().0, "a remote deletion has no local undo entry");
    assert!(read(&mut docs[0], LiveRequest::Export).is_empty());
    reopen(&mut docs[0], 1);
}

fn object(page: &str, id: &str) -> String {
    format!(r#"{{"type":"object","page":"{page}","id":"{id}"}}"#)
}

fn container(page: &str) -> String {
    format!(r#"{{"type":"page","page":"{page}"}}"#)
}

#[test]
fn live_editing_lease_scopes_follow_the_schema() {
    let (mut doc, clips) = project();
    let view = doc.inspect().unwrap();
    let sequence = format!("sequence:{}", view["sequence"]["id"]);
    let track_of = |clip: &Value| {
        let track =
            view["sequence"]["video"].as_array().unwrap().iter().find(|t| t["items"].as_array().unwrap().iter().any(|c| c["clip"] == *clip)).unwrap();
        format!("track:{}", track["id"])
    };
    let (t0, t1) = (track_of(&clips[0]), track_of(&clips[1]));
    let (c0, c1) = (format!("clip:{}", clips[0]), format!("clip:{}", clips[1]));
    let scopes = |doc: &FilmDocument, id: &str, params: Value| doc.lease_scopes(id, params).unwrap();

    // A clip edit takes the clip under its track and sequence, nothing else.
    let rename = scopes(&doc, "clip.rename", json!({"clip":clips[0],"name":"x"}));
    assert!(rename.contains(&object(&t0, &c0)) && rename.contains(&object(&sequence, &c0)), "{rename:?}");
    assert!(!rename.iter().any(|s| s.contains(&c1) || s.contains(r#""type":"page""#)), "{rename:?}");
    // Several clips: each of them.
    let enable = scopes(&doc, "clip.enable", json!({"clips":clips}));
    assert!(enable.contains(&object(&t0, &c0)) && enable.contains(&object(&t1, &c1)), "{enable:?}");
    // Deleting takes the object; a ripple delete takes the track it shifts.
    let delete = scopes(&doc, "edit.delete", json!({"clips":[clips[0]]}));
    assert!(delete.contains(&object(&t0, &c0)) && !delete.contains(&container(&t0)), "{delete:?}");
    let ripple = scopes(&doc, "edit.rippleDelete", json!({"clips":[clips[0]]}));
    assert!(ripple.contains(&container(&t0)), "{ripple:?}");
    // Track order, additions and deletions take the sequence.
    let add = scopes(&doc, "sequence.addTracks", json!({"video":1,"audio":0,"videoAfter":"first"}));
    assert!(add.contains(&container(&sequence)), "{add:?}");
    let gone = scopes(&doc, "sequence.deleteTrack", json!({"track":view["sequence"]["video"][1]["id"]}));
    assert!(gone.contains(&container(&sequence)), "{gone:?}");
    // Typing into a title merges and takes no lease; personal state takes none.
    assert!(scopes(&doc, "graphics.setText", json!({"clip":clips[0],"layer":0,"text":"Typed"})).is_empty());
    assert!(scopes(&doc, "timeline.select", json!({"clips":[clips[1]]})).is_empty());
    assert!(scopes(&doc, "playhead.set", json!({"frame":4})).is_empty());
    // A failed trial cannot tell what the edit changes: refused (L4), and the scratch run leaves
    // the document alone.
    let version = doc.version().unwrap();
    assert!(doc.lease_scopes("clip.rename", json!({"clip":999_999,"name":"x"})).is_err());
    assert_eq!(doc.version().unwrap(), version);
    // The containers a container lease covers.
    let parents = doc.lease_parents();
    assert_eq!(parents[&c0], json!([t0]));
    assert_eq!(parents[&t0], json!([sequence]));
    edit(&mut doc, "clip.rename", json!({"clip":clips[1],"name":"kept"}));
}
