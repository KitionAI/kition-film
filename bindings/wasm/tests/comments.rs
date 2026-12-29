//! Comment threads on a project (KitCommon CM-C): on a clip or at a time of a sequence, beside the
//! edit (not markers), written as their caller, one undo step each, kept in the file.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_film_engine::Origin;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

fn run(doc: &mut FilmDocument, id: &str, params: Value) -> Value {
    doc.execute(id, params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// A project with two mattes on V1, at 0 s and 4 s: the clips' ids and the sequence's.
fn project() -> (FilmDocument, Vec<u64>, u64) {
    let mut doc = FilmDocument::create("Review.kfilm", 64, 36).unwrap();
    for (color, at) in [("#ff0000", 0.0), ("#0000ff", 4.0)] {
        let matte = run(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": color}, "duration": 508032000000_i64 }));
        run(
            &mut doc,
            "timeline.place",
            json!({ "item": matte["item"], "track": "V1", "time": kition_film_engine::time::Tick::from_seconds_f64(at).0 }),
        );
    }
    let inspected = doc.inspect().unwrap();
    let clips = inspected["sequence"]["video"][0]["items"].as_array().unwrap().iter().map(|clip| clip["clip"].as_u64().unwrap()).collect();
    let sequence = inspected["project"]["activeSequence"].as_u64().unwrap_or_else(|| panic!("{}", inspected["project"]));
    (doc, clips, sequence)
}

fn threads(doc: &mut FilmDocument) -> Vec<Value> {
    run(doc, "comment.list", json!({}))["threads"].as_array().unwrap().clone()
}

#[test]
fn threads_on_a_clip_and_at_a_time_follow_the_edit_and_leave_it_unchanged() {
    let (mut doc, clips, sequence) = project();
    assert!(doc.commands().iter().any(|command| command.id == "comment.add" && command.mutates));
    let edit = |doc: &FilmDocument| {
        let mut project = serde_json::to_value(kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project).unwrap();
        project.as_object_mut().unwrap().remove("next_id");
        project
    };
    let project_before = edit(&doc);

    let on_clip = run(
        &mut doc,
        "comment.add",
        json!({ "anchor": { "ids": [format!("clip:{}", clips[1])], "label": "Blue" }, "body": "Too long?", "author": "user:ann", "name": "Ann" }),
    );
    let at_time = run(
        &mut doc,
        "comment.add",
        json!({ "anchor": { "page": format!("sequence:{sequence}"), "time": 254_016_000_000_i64 + 63_504_000_000 }, "body": "A beat here", "author": "user:ann" }),
    );
    let listed = threads(&mut doc);
    assert_eq!(listed.len(), 2);
    let first = listed.iter().find(|thread| thread["id"] == on_clip["id"]).unwrap();
    assert_eq!((first["clip"].as_u64(), first["sequence"].as_u64()), (Some(clips[1]), Some(sequence)));
    // `time` in ticks; the tolerance is 1e-6 s, 254,016 ticks.
    assert!((first["time"].as_i64().unwrap() - 4 * 254_016_000_000).abs() < 254_016, "{first}");
    assert!(!first["anchor"]["ids"][0].as_str().unwrap().starts_with("clip:"), "stored by the KDM state's ids: {first}");
    assert_eq!(first["comments"][0]["name"], "Ann");
    let second = listed.iter().find(|thread| thread["id"] == at_time["id"]).unwrap();
    assert!(second.get("clip").is_none() && (second["time"].as_i64().unwrap() - 254_016_000_000 - 63_504_000_000).abs() < 254_016, "{second}");
    assert_eq!(edit(&doc), project_before, "comments change nothing of the edit");
    assert!(doc.inspect().unwrap()["sequence"]["markers"].as_array().is_none_or(Vec::is_empty), "and are no markers");

    // Replies, edits by the author only, resolving.
    let thread = on_clip["id"].as_str().unwrap().to_owned();
    let reply = run(&mut doc, "comment.reply", json!({ "id": thread, "body": "Trim it", "author": "user:ann" }));
    let bob = Origin::person("user:bob");
    let refused = doc.execute_as("comment.edit", json!({ "id": reply["id"], "body": "mine now" }), &bob).unwrap_err();
    assert!(refused.contains("only its author"), "{refused}");
    run(&mut doc, "comment.edit", json!({ "id": reply["id"], "body": "Trim it by a second", "author": "user:ann" }));
    run(&mut doc, "comment.resolve", json!({ "id": thread }));
    let now = threads(&mut doc).into_iter().find(|t| t["id"] == thread.as_str()).unwrap();
    assert_eq!((now["resolved"].as_bool(), now["comments"][1]["body"].as_str()), (Some(true), Some("Trim it by a second")));
    assert_eq!(run(&mut doc, "comment.list", json!({ "resolved": false }))["threads"].as_array().unwrap().len(), 1);

    // Moved to the other clip; undo takes back the move only, the project unchanged.
    run(&mut doc, "comment.move", json!({ "id": thread, "anchor": { "ids": [format!("clip:{}", clips[0])] } }));
    assert_eq!(threads(&mut doc).into_iter().find(|t| t["id"] == thread.as_str()).unwrap()["clip"].as_u64(), Some(clips[0]));
    run(&mut doc, "edit.undo", json!({}));
    assert_eq!(
        threads(&mut doc).into_iter().find(|t| t["id"] == thread.as_str()).unwrap()["clip"].as_u64(),
        Some(clips[1]),
        "undo takes the move back"
    );
    assert_eq!(edit(&doc), project_before);

    // Kept in the file, beside the content.
    let saved = doc.save(None).unwrap();
    let mut reopened = FilmDocument::open("Review.kfilm", &saved).unwrap();
    assert_eq!(threads(&mut reopened).len(), 2, "the threads are in the file");

    run(&mut doc, "comment.delete", json!({ "id": at_time["id"] }));
    assert!(threads(&mut doc).iter().all(|t| t["id"] != at_time["id"]));
}

#[test]
fn bad_anchors_and_texts_are_refused_and_thread_commands_hold_the_thread() {
    let (mut doc, clips, sequence) = project();
    for (anchor, why) in [
        (json!({}), "no place"),
        (json!({ "page": format!("sequence:{sequence}") }), "a sequence without a time"),
        (json!({ "page": format!("sequence:{sequence}"), "time": -1 }), "a time before the start"),
        (json!({ "ids": [format!("clip:{}", clips[0])], "time": 0 }), "clips and a time"),
        (json!({ "ids": ["clip:999999"] }), "no such clip"),
        (json!({ "ids": [format!("clip:{}", clips[0])], "page": "sequence:999999" }), "no such sequence"),
        (json!({ "ids": [format!("clip:{}", clips[0])], "color": "red" }), "an unknown key"),
    ] {
        assert!(doc.execute("comment.add", json!({ "anchor": anchor, "body": "x" })).is_err(), "{why}");
    }
    assert!(doc.execute("comment.add", json!({ "anchor": { "ids": [format!("clip:{}", clips[0])] }, "body": "   " })).is_err(), "a blank comment");
    assert!(threads(&mut doc).is_empty());
    let made = run(&mut doc, "comment.add", json!({ "anchor": { "ids": [format!("clip:{}", clips[0])] }, "body": "ok" }));
    let id = made["id"].as_str().unwrap();
    assert_eq!(doc.lease_scopes("comment.add", json!({ "anchor": {}, "body": "x" })), Ok(Vec::<String>::new()), "a new thread takes no lease");
    assert!(id.starts_with("thread:"), "a thread's id is thread:<its KDM object id>: {id}");
    assert_eq!(doc.lease_scopes("comment.reply", json!({ "id": id, "body": "x" })), Ok(vec![id.to_owned()]));
    // A comment's own commands name the comment, and hold its thread.
    let comment = threads(&mut doc)[0]["comments"][0]["id"].clone();
    assert_eq!(doc.lease_scopes("comment.edit", json!({ "id": comment, "body": "x" })), Ok(vec![id.to_owned()]));
    assert_eq!(doc.lease_scopes("comment.delete", json!({ "id": comment })), Ok(vec![id.to_owned()]));
    assert!(doc.lease_scopes("comment.edit", json!({ "id": "comment:none", "body": "x" })).is_err(), "no thread to hold");
}

/// Only the page's own person names themselves: another person writes as who their origin says, and a comment
/// is not theirs because they gave its author, or because they are served under the same name.
#[test]
fn another_person_is_who_their_origin_says() {
    use kition_kit::comments::CommentMembers;
    let (mut doc, clips, _) = project();
    doc.set_comment_name("Ann");
    let anchor = json!({ "ids": [format!("clip:{}", clips[0])] });
    run(&mut doc, "comment.add", json!({ "anchor": anchor, "body": "Ann's", "author": "user:ann", "name": "Ann" }));
    let comment = threads(&mut doc)[0]["comments"][0]["id"].clone();
    let bob = Origin::person("user:bob");
    let forged = doc.execute_as("comment.edit", json!({ "id": comment, "body": "Bob's", "author": "user:ann" }), &bob).unwrap_err();
    assert!(forged.contains("author"), "{forged}");
    assert!(doc.execute_as("comment.edit", json!({ "id": comment, "body": "Bob's" }), &bob).is_err());
    let thread = threads(&mut doc)[0]["id"].clone();
    doc.execute_as("comment.reply", json!({ "id": thread, "body": "And mine" }), &bob).unwrap();
    let comments = threads(&mut doc)[0]["comments"].clone();
    assert_eq!((&comments[0]["body"], &comments[0]["author"]), (&json!("Ann's"), &json!("user:ann")));
    assert_eq!((&comments[1]["author"], comments[1].get("name")), (&json!("user:bob"), None));
}

#[test]
fn comment_navigation_uses_the_listed_anchors_without_writing() -> Result<(), String> {
    let (mut doc, _, sequence) = project();
    for x in [1, 2] {
        doc.execute(
            "comment.add",
            json!({"body":format!("Review {x}"), "anchor":{"page":format!("sequence:{sequence}"),"time":x * 254_016_000_000_i64}}),
        )?;
    }
    let commands = doc.commands();
    for id in ["comment.goto", "comment.next", "comment.previous"] {
        assert!(commands.iter().any(|c| c.id == id && !c.mutates && c.enabled), "{id}");
        assert!(!doc.agent_commands().iter().any(|c| c.id == id), "{id} is for the editor");
    }
    let before = doc.execute("comment.list", json!({}))?;
    let first = &before["threads"][0];
    let second = &before["threads"][1];
    assert_ne!(first["id"], second["id"]);
    let visit = doc.execute("comment.goto", json!({"id":first["id"]}))?;
    for command in kition_kit::comments::NAVIGATION {
        assert!(doc.lease_scopes(command, json!({"id":first["id"]}))?.is_empty());
    }
    assert_eq!(doc.execute_as("comment.goto", json!({"id":first["id"]}), &kition_film_engine::kdm_bridge::local_person())?, visit);
    assert_eq!(visit, json!({"id":first["id"],"anchor":first["anchor"]}));
    assert_eq!(doc.execute("comment.previous", json!({"id":first["id"]}))?["anchor"], second["anchor"]);
    assert_eq!(doc.execute("comment.next", json!({"id":second["id"]}))?["id"], first["id"]);
    assert!(doc.execute("comment.goto", json!({"id":"missing"})).is_err());
    assert_eq!(doc.execute("comment.list", json!({}))?, before);
    Ok(())
}

/// A thread on several clips of one sequence: it shows at the earliest start of those still there,
/// moves with them, stays while one of them is left, and loses its place only when all are gone;
/// undo brings it back. Clips of two sequences in one anchor are refused.
#[test]
fn a_thread_on_several_clips_stays_until_all_of_them_are_gone() {
    let (mut doc, clips, sequence) = project();
    let made = run(
        &mut doc,
        "comment.add",
        json!({ "anchor": { "ids": [format!("clip:{}", clips[1]), format!("clip:{}", clips[0])], "label": "Two shots" }, "body": "Both too dark?" }),
    );
    let thread = made["id"].as_str().unwrap().to_owned();
    let listed = |doc: &mut FilmDocument| threads(doc).into_iter().find(|t| t["id"] == thread.as_str()).unwrap();
    let ticks = |value: &Value| value.as_i64().unwrap();
    const SECOND: i64 = 254_016_000_000;
    let now = listed(&mut doc);
    assert_eq!(now["anchor"]["ids"].as_array().unwrap().len(), 2, "both clips are kept, by the KDM state's ids: {now}");
    assert!(now["anchor"]["page"].is_string(), "the sequence is filled in from the clips: {now}");
    assert_eq!(now["clips"], json!([clips[1], clips[0]]), "the clips still there, in the anchor's order: {now}");
    assert_eq!((now["clip"].as_u64(), now["sequence"].as_u64()), (Some(clips[1]), Some(sequence)));
    assert!(ticks(&now["time"]).abs() < 254_016, "at the earliest start, 0 s: {now}");

    // The first clip deleted: the thread stays on the other, at its start.
    run(&mut doc, "edit.delete", json!({ "clips": [clips[0]] }));
    let one = listed(&mut doc);
    assert!(one.get("orphaned").is_none(), "{one}");
    assert_eq!(one["clips"], json!([clips[1]]));
    assert!((ticks(&one["time"]) - 4 * SECOND).abs() < 254_016, "at the other clip's start: {one}");
    // Both deleted: it loses its place, and keeps its anchor.
    run(&mut doc, "edit.delete", json!({ "clips": [clips[1]] }));
    let gone = listed(&mut doc);
    assert_eq!(gone["orphaned"], json!(true), "{gone}");
    assert!(gone.get("clips").is_none() && gone.get("time").is_none(), "{gone}");
    assert_eq!(gone["anchor"], now["anchor"], "the anchor as written");
    // Undo puts the clips back, and the thread on them.
    run(&mut doc, "edit.undo", json!({}));
    run(&mut doc, "edit.undo", json!({}));
    let back = listed(&mut doc);
    assert!(back.get("orphaned").is_none() && back["clips"] == json!([clips[1], clips[0]]), "{back}");

    // Clips of two sequences in one anchor are refused.
    run(&mut doc, "sequence.new", json!({ "name": "Other", "width": 64, "height": 36 }));
    let open = doc.inspect().unwrap()["project"]["activeSequence"].as_u64().unwrap();
    assert_ne!(open, sequence, "the new sequence is open");
    let matte = run(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": "#00ff00"}, "duration": 508032000000_i64 }));
    run(&mut doc, "timeline.place", json!({ "item": matte["item"], "track": "V1", "time": 0 }));
    let elsewhere = doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["clip"].as_u64().unwrap();
    let refused =
        doc.execute("comment.add", json!({ "anchor": { "ids": [format!("clip:{}", clips[0]), format!("clip:{elsewhere}")] }, "body": "x" }));
    assert!(refused.is_err_and(|error| error.contains("one sequence")), "clips of two sequences are refused");
}

fn bodies(doc: &mut FilmDocument) -> Vec<String> {
    let mut all: Vec<String> = threads(doc).iter().map(|t| t["comments"][0]["body"].as_str().unwrap().to_owned()).collect();
    all.sort();
    all
}

/// regressions/issue-changed-kfilm-brings-its-comments: a `.kfilm` holds its comments, so when
/// the file changed since the host stored its KDM state (saved by another copy with other comments),
/// the file's threads replace the KDM state's; while the file is unchanged, the KDM state's stay, a
/// commenter's (which lives in the KDM state alone) among them.
#[test]
fn a_changed_kfilm_brings_its_own_comments_and_an_unchanged_one_keeps_the_kdm_states() {
    let (mut doc, _, sequence) = project();
    let page = format!("sequence:{sequence}");
    run(&mut doc, "comment.add", json!({ "anchor": { "page": page, "time": 254_016_000_000_i64 }, "body": "In the file" }));
    let saved = doc.save(None).unwrap();
    doc.mark_saved();
    // A commenter's thread: written to the KDM state the host stores, never to the file.
    run(&mut doc, "comment.add", json!({ "anchor": { "page": page, "time": 508_032_000_000_i64 }, "body": "From the commenter" }));
    let stored = doc.snapshot().unwrap();

    // The file is the one the KDM state was stored with: the commenter's thread stays.
    let mut same = FilmDocument::open_with_kdm_state_keeping("Review.kfilm", &saved, &stored, &[], true).unwrap();
    assert!(same.has_kdm_state());
    assert_eq!(bodies(&mut same), ["From the commenter", "In the file"]);

    // Another copy changed the file's comments and saved it.
    let mut other = FilmDocument::open("Review.kfilm", &saved).unwrap();
    let first = threads(&mut other)[0]["id"].clone();
    run(&mut other, "comment.delete", json!({ "id": first }));
    run(&mut other, "comment.add", json!({ "anchor": { "page": page, "time": 762_048_000_000_i64 }, "body": "Saved elsewhere" }));
    let changed = other.save(None).unwrap();
    for mut reopened in [
        FilmDocument::open_with_kdm_state_keeping("Review.kfilm", &changed, &stored, &[], false).unwrap(),
        FilmDocument::open_with_kdm_state("Review.kfilm", &changed, &stored, &[]).unwrap(),
    ] {
        assert!(reopened.has_kdm_state());
        assert_eq!(bodies(&mut reopened), ["Saved elsewhere"], "the changed file's comments win");
    }
}

/// A step the editor runs for its person (an agent origin labelled `ai/run`) writes the person's
/// display name, never `ai/run`; any other agent writes its own name (document-data-1218 R6).
#[test]
fn a_step_the_editor_runs_writes_the_persons_name_and_an_agent_its_own() {
    use kition_kit::comments::CommentMembers;
    let (mut doc, clips, _) = project();
    doc.set_comment_name("Robin");
    let anchor = json!({ "ids": [format!("clip:{}", clips[0])] });
    let run_step = Origin::agent("person:local").with_label(kition_kit::comments::RUN_LABEL);
    doc.execute_as("comment.add", json!({ "anchor": anchor, "body": "From the page" }), &run_step).unwrap();
    let named = Origin::agent("person:local").with_label("claude-code-x3k9");
    doc.execute_as("comment.add", json!({ "anchor": anchor, "body": "From the agent" }), &named).unwrap();
    let names: Vec<(String, Value)> = threads(&mut doc)
        .iter()
        .map(|thread| (thread["comments"][0]["body"].as_str().unwrap().to_owned(), thread["comments"][0]["name"].clone()))
        .collect();
    assert!(names.contains(&("From the page".to_owned(), json!("Robin"))), "{names:?}");
    assert!(names.contains(&("From the agent".to_owned(), json!("claude-code-x3k9"))), "{names:?}");
}

/// What a saved project holds beside its content: its document id, its comments' texts, and its
/// entries this build does not know.
fn kept(bytes: &[u8]) -> (String, Vec<String>, Vec<(String, Vec<u8>)>) {
    let mut reopened = FilmDocument::open("Review.kfilm", bytes).unwrap();
    let texts = threads(&mut reopened)
        .iter()
        .inspect(|thread| assert!(thread["orphaned"].is_null(), "the thread is on its clip: {thread}"))
        .flat_map(|thread| thread["comments"].as_array().unwrap().clone())
        .map(|comment| comment["body"].as_str().unwrap().to_owned())
        .collect();
    let parts = kition_film_format::container::read(bytes).unwrap();
    (parts.meta.doc_id, texts, parts.extra)
}

/// A project with a comment thread on its second clip and an entry this build does not know, as it
/// opens from its file: the project, its bytes, the first clip and the sequence.
fn reviewed() -> (FilmDocument, Vec<u8>, u64) {
    let (mut doc, clips, _) = project();
    let anchor = json!({ "ids": [format!("clip:{}", clips[1])] });
    run(&mut doc, "comment.add", json!({ "anchor": anchor, "body": "Too long?", "author": "user:ann" }));
    let mut parts = kition_film_format::container::read(&doc.save(None).unwrap()).unwrap();
    parts.extra.push(("later/notes.json".into(), b"{\"kept\":true}".to_vec()));
    let bytes = kition_film_format::container::write(&parts).unwrap();
    (FilmDocument::open("Review.kfilm", &bytes).unwrap(), bytes, clips[0])
}

/// The KDM state keeps fewer undo steps than the history. Undoing past them goes on from the
/// history's own snapshots and leaves the document what it is: its id, its comment threads and the
/// entries its file had, in the person's scope and in an agent's; and the steps redo.
#[test]
fn undoing_past_the_kdm_states_steps_keeps_the_document() {
    const EDITS: usize = 101;
    for origin in [None, Some(Origin::agent("agent:test"))] {
        let (mut doc, bytes, clip) = reviewed();
        let before = kept(&bytes);
        assert_eq!((before.1.len(), before.2.len()), (1, 1));
        let name = |doc: &FilmDocument| doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["name"].clone();
        let original = name(&doc);
        let step = |doc: &mut FilmDocument, command: &str, params: Value| match &origin {
            Some(origin) => doc.execute_as(command, params, origin).unwrap(),
            None => run(doc, command, params),
        };
        for edit in 0..EDITS {
            match &origin {
                Some(_) => step(&mut doc, "clip.set", json!({ "ids": [format!("clip:{clip}")], "name": format!("Take {edit}") })),
                None => step(&mut doc, "clip.rename", json!({ "clip": clip, "name": format!("Take {edit}") })),
            };
        }
        for edit in (0..EDITS).rev() {
            assert_eq!(name(&doc), format!("Take {edit}"));
            step(&mut doc, "edit.undo", json!({}));
        }
        assert_eq!(name(&doc), original, "every edit is taken back");
        assert_eq!(doc.kdm_resets(), 0, "the project never left its KDM state");
        let saved = doc.save(None).unwrap();
        assert_eq!(kept(&saved), before);
        let project = |bytes: &[u8]| serde_json::to_value(kdm_model::normalize(&kdm_model::file::decode(bytes).unwrap().project)).unwrap();
        assert_eq!(project(&saved), project(&bytes), "the project of before the first edit");
        for _ in 0..EDITS {
            step(&mut doc, "edit.redo", json!({}));
        }
        assert_eq!(name(&doc), format!("Take {}", EDITS - 1), "every edit is made again");
        assert_eq!(kept(&doc.save(None).unwrap()), before);
    }
}

/// A comment is in the KDM state alone, which keeps fewer undo steps than the history. Undoing a comment
/// past them is refused with that reason: the step stays in the history, and the comment in the document
/// and in its file. The undo answered that the comment was undone, and the next save had it.
#[test]
fn a_comment_that_cannot_be_taken_back_is_not_said_to_be_undone() {
    let (mut doc, _, clip) = reviewed();
    let rename = |doc: &mut FilmDocument, name: String| run(doc, "clip.rename", json!({ "clip": clip, "name": name }));
    let comment = json!({ "anchor": { "ids": [format!("clip:{clip}")] }, "body": "Later", "author": "user:ann" });
    run(&mut doc, "comment.add", comment);
    for edit in 0..100 {
        rename(&mut doc, format!("Take {edit}"));
    }
    for _ in 0..100 {
        assert!(run(&mut doc, "edit.undo", json!({}))["undone"].is_string());
    }
    for _ in 0..2 {
        let refused = doc.execute("edit.undo", json!({})).unwrap_err();
        assert!(refused.contains("is a comment"), "{refused}");
        assert_eq!(doc.undo().unwrap_err(), refused);
        assert_eq!(run(&mut doc, "history.list", json!({}))["undo"], json!(["Comment"]), "the step is not used up");
    }
    assert_eq!(threads(&mut doc).len(), 2);
    let saved = doc.save(None).unwrap();
    assert_eq!(kept(&saved).1.len(), 2, "the file has what the panel lists");
    for _ in 0..100 {
        assert!(run(&mut doc, "edit.redo", json!({}))["redone"].is_string());
    }
    assert_eq!(threads(&mut doc).len(), 2);
}

/// A comment that cannot be taken back is refused once and is no step any more: the edits made before it
/// are undone next. It stood in their way for as long as the project was open.
#[test]
fn a_comment_that_cannot_be_taken_back_does_not_keep_the_edits_before_it() {
    let (mut doc, _, clip) = reviewed();
    let name = |doc: &mut FilmDocument| doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["name"].clone();
    let rename = |doc: &mut FilmDocument, name: String| run(doc, "clip.rename", json!({ "clip": clip, "name": name }));
    let own = name(&mut doc);
    rename(&mut doc, "First".into());
    run(&mut doc, "comment.add", json!({ "anchor": { "ids": [format!("clip:{clip}")] }, "body": "Later", "author": "user:ann" }));
    for edit in 0..100 {
        rename(&mut doc, format!("Take {edit}"));
    }
    for _ in 0..100 {
        assert!(run(&mut doc, "edit.undo", json!({}))["undone"].is_string());
    }
    assert_eq!(name(&mut doc), "First");
    let refused = doc.execute("edit.undo", json!({})).unwrap_err();
    assert!(refused.contains("was a comment") && refused.contains("Undo goes on"), "{refused}");
    assert!(run(&mut doc, "edit.undo", json!({}))["undone"].is_string());
    assert_eq!(name(&mut doc), own, "the edit before the comment is taken back");
    assert_eq!(run(&mut doc, "history.list", json!({}))["undo"], json!([]));
    assert_eq!(threads(&mut doc).len(), 2, "and the comment stays");
    for _ in 0..101 {
        assert!(run(&mut doc, "edit.redo", json!({}))["redone"].is_string());
    }
    assert_eq!(name(&mut doc), "Take 99");
    assert_eq!(threads(&mut doc).len(), 2);
}

/// The same while a trim is played that has not moved yet: the host's own Undo and the command both say why, and
/// the next one takes the edit before the comment back.
#[test]
fn a_comment_that_cannot_be_taken_back_is_told_while_a_trim_is_played() {
    type Undo = fn(&mut FilmDocument) -> Result<bool, String>;
    let ways: [(&str, Undo); 2] =
        [("the host", |doc| doc.undo().map(|(done, _)| done)), ("the command", |doc| Ok(doc.execute("edit.undo", json!({}))?["undone"].is_string()))];
    for (way, undo) in ways {
        let (mut doc, _, clip) = reviewed();
        let name = |doc: &mut FilmDocument| doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["name"].clone();
        let rename = |doc: &mut FilmDocument, name: String| run(doc, "clip.rename", json!({ "clip": clip, "name": name }));
        let own = name(&mut doc);
        rename(&mut doc, "First".into());
        run(&mut doc, "comment.add", json!({ "anchor": { "ids": [format!("clip:{clip}")] }, "body": "Later", "author": "user:ann" }));
        for edit in 0..100 {
            rename(&mut doc, format!("Take {edit}"));
        }
        for _ in 0..100 {
            assert_eq!(undo(&mut doc), Ok(true), "{way}");
        }
        run(&mut doc, "trim.selectEditPoint", json!({ "clip": clip, "edge": "out", "kind": "trim" }));
        run(&mut doc, "trim.shuttle", json!({ "direction": "forward", "clock": 0 }));
        let refused = undo(&mut doc).unwrap_err();
        assert!(refused.contains("was a comment") && refused.contains("Undo goes on"), "{way}: {refused}");
        let trim = run(&mut doc, "trim.tick", json!({ "clock": 0 }));
        assert!(trim["playing"] == true && trim["dynamic"]["speed"] == 1.0, "{way}: the trim is still played, {trim}");
        assert_eq!(name(&mut doc), "First", "{way}");
        assert_eq!(undo(&mut doc), Ok(true), "{way}");
        assert_eq!(name(&mut doc), own, "{way}: the edit before the comment is taken back");
        assert_eq!(threads(&mut doc).len(), 2, "{way}: and the comment stays");
    }
}

/// The redo of a comment the KDM state no longer holds says so, and the edits made after the comment are
/// still made again. It answered that the comment was made again, and there was none.
#[test]
fn a_comment_that_cannot_be_made_again_is_told_and_the_edits_after_it_are_redone() {
    let (mut doc, _, clip) = reviewed();
    let rename = |doc: &mut FilmDocument, name: String| run(doc, "clip.rename", json!({ "clip": clip, "name": name }));
    for edit in 0..101 {
        rename(&mut doc, format!("Take {edit}"));
    }
    run(&mut doc, "comment.add", json!({ "anchor": { "ids": [format!("clip:{clip}")] }, "body": "Later", "author": "user:ann" }));
    rename(&mut doc, "Last".into());
    // The comment is taken back while the KDM state holds it, and the oldest edits by their snapshots.
    for _ in 0..103 {
        assert!(run(&mut doc, "edit.undo", json!({}))["undone"].is_string());
    }
    assert_eq!(threads(&mut doc).len(), 1);
    for _ in 0..101 {
        assert!(run(&mut doc, "edit.redo", json!({}))["redone"].is_string());
    }
    let refused = doc.execute("edit.redo", json!({})).unwrap_err();
    assert!(refused.contains("was a comment"), "{refused}");
    assert!(run(&mut doc, "edit.redo", json!({}))["redone"].is_string());
    assert_eq!(doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["name"], "Last");
    assert_eq!(threads(&mut doc).len(), 1);
}

/// A project the KDM state cannot hold (bins nested past its depth) leaves it, and is the same
/// document when it can be held again: its id, its comment threads on their clips, and the entries
/// its file had.
#[test]
fn a_project_that_left_its_kdm_state_stays_the_same_document() {
    let (mut doc, bytes, _) = reviewed();
    let before = kept(&bytes);
    let mut parent = Value::Null;
    for level in 0..70 {
        parent = run(&mut doc, "bin.add", json!({ "name": format!("Level {level}"), "parent": parent }))["bin"].clone();
    }
    assert_eq!(doc.kdm_resets(), 1);
    assert_eq!(threads(&mut doc).len(), 1, "the thread is listed meanwhile");
    for _ in 0..70 {
        run(&mut doc, "edit.undo", json!({}));
    }
    assert_eq!(kept(&doc.save(None).unwrap()), before, "saved before another edit");
    run(&mut doc, "bin.add", json!({ "name": "Selects" }));
    assert_eq!(kept(&doc.save(None).unwrap()), before, "and after one");
    assert_eq!(doc.kdm_resets(), 1);
}
