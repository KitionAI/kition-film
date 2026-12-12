//! An agent working through the person's editor (the page's engine: `ai/inspect`, `ai/commands`,
//! `ai/run` of the Kit UI protocol) meets the face the headless `kition-film` serves it
//! (kition-sdk `KitDocument::agent_inspect`, `agent_commands`), whatever this process serves the
//! person: the project as `items` and `sequences` with typed ids and no editor state, only the
//! commands an agent may call, and its steps (`executeAs` with an agent's origin) in its own forms.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_film_engine::Origin;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

fn run(doc: &mut FilmDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))
}

/// A 24 fps sequence with a red matte on V1, as the person makes it in the editor.
fn film() -> FilmDocument {
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let red = run(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": "#FF0000"}, "duration": { "seconds": 2 } }));
    run(&mut doc, "timeline.place", json!({ "item": red["item"], "track": "V1", "time": { "seconds": 0 } }));
    doc
}

/// The agent's read through the editor is the project as `items` and `sequences`, every object by
/// its typed id; the editor's state (the open sequence, the playhead, the project tree as the
/// editor draws it) and the session's bookkeeping are not in it. The person's `inspect()` keeps them.
#[test]
fn an_agent_reads_the_project_in_its_own_words_through_the_editor() {
    let doc = film();
    let person = doc.inspect().unwrap();
    let agent = doc.agent_inspect().unwrap();
    for key in ["sequence", "playhead", "ticksPerSecond", "sequenceSizes", "prefsRevision", "stateDigest"] {
        assert!(person.get(key).is_some(), "the person's inspect has `{key}`");
        assert!(agent.get(key).is_none(), "the agent's read has no `{key}`: {agent}");
    }
    for pointer in ["/project/root", "/project/activeSequence", "/project/revision", "/canUndo"] {
        assert!(agent.pointer(pointer).is_none(), "the agent's read has no `{pointer}`: {agent}");
    }
    assert_eq!(agent["items"], person["items"], "the items as the agent reads them");
    assert_eq!(agent["sequences"], person["sequences"], "the sequences as the agent reads them");
    let sequence = &agent["sequences"][0];
    assert!(sequence["id"].as_str().unwrap().starts_with("sequence:"), "{sequence}");
    let clip = &sequence["tracks"].as_array().unwrap().iter().find(|track| track["label"] == "V1").unwrap()["clips"][0];
    assert!(clip["id"].as_str().unwrap().starts_with("clip:"), "{clip}");
    assert!(clip["item"].as_str().unwrap().starts_with("item:"), "{clip}");
}

/// The commands offered to an agent through the editor are those it may call, as the headless
/// `kition-film` lists them: the agent's set with its own parameters (`clip.set`, `marker.add`
/// naming its sequence), and the editor's commands it shares; none of the editor's own
/// (`agent.editorOnly`), each of which an agent's step is refused, naming the kept way.
#[test]
fn an_agent_is_offered_only_its_own_commands_through_the_editor() {
    let mut doc = film();
    let offered = doc.agent_commands();
    let ids: Vec<&str> = offered.iter().map(|command| command.id.as_str()).collect();
    for id in ["clip.set", "timeline.place", "timeline.razor", "marker.add", "edit.undo", "file.render", "comment.add"] {
        assert!(ids.contains(&id), "{id} is offered: {ids:?}");
    }
    for id in ["clip.rename", "clip.enable", "playhead.set", "sequence.addEdit", "history.list", "job.list", "file.newProject", "comment.delete"] {
        assert!(!ids.contains(&id), "{id} is the editor's, not offered: {ids:?}");
    }
    let marker = offered.iter().find(|command| command.id == "marker.add").unwrap();
    let schema = marker.schema.as_ref().unwrap();
    assert!(schema.get("sequence").is_some() && schema.get("start").is_some(), "the agent's marker.add: {schema}");
    assert!(schema.get("time").is_none() && schema.get("target").is_none(), "not the editor's marker.add: {schema}");
    let editor: Vec<String> = doc.commands().into_iter().map(|command| command.id).collect();
    assert!(editor.iter().any(|id| id == "clip.rename"), "the person's editor still lists its own commands");
    // Every command offered runs for the agent: none is refused as the editor's.
    let agent = Origin::agent("agent:test");
    for id in &ids {
        if let Err(error) = doc.execute_as(id, json!({}), &agent) {
            assert!(!error.contains("agent.editorOnly") && !error.contains("unknown command"), "{id} is offered but refused: {error}");
        }
    }
    let refused = doc.execute_as("clip.rename", json!({ "clip": 1, "name": "X" }), &agent).unwrap_err();
    assert!(refused.contains("agent.editorOnly") && refused.contains("clip.set"), "{refused}");
}
