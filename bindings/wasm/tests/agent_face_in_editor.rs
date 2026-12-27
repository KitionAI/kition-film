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
    let red = run(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": "#FF0000"}, "duration": 508032000000_i64 }));
    run(&mut doc, "timeline.place", json!({ "item": red["item"], "track": "V1", "time": 0 }));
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
    for id in ["clip.set", "timeline.place", "timeline.razor", "marker.add", "edit.undo", "file.render", "comment.add", "comment.delete"] {
        assert!(ids.contains(&id), "{id} is offered: {ids:?}");
    }
    for id in ["clip.rename", "clip.enable", "playhead.set", "sequence.addEdit", "history.list", "job.list", "file.newProject"] {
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

/// The In and Out points a person marked on an item say what they place. An agent's place without
/// `sourceIn` shows the item from its own start, a subclip from the start of its range, and without
/// `duration` to its own end.
#[test]
fn an_agents_place_starts_at_the_items_own_start_not_at_a_persons_mark() {
    const SECOND: i64 = 254_016_000_000;
    let mut doc = film();
    let matte = run(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": "#00FF00"}, "duration": 10 * SECOND }))["item"].clone();
    let sub = run(&mut doc, "clip.makeSubclip", json!({ "id": matte, "start": 2 * SECOND, "end": 4 * SECOND }))["item"].clone();
    run(&mut doc, "project.setMarks", json!({ "id": matte, "markIn": 5 * SECOND, "markOut": 7 * SECOND }));
    let track = doc.agent_inspect().unwrap()["sequences"][0]["tracks"].as_array().unwrap().iter().find(|t| t["label"] == "V2").unwrap()["id"].clone();
    // The agent cannot see the marks: the parameter says how long a clip without it is.
    let offered = doc.agent_commands().into_iter().find(|command| command.id == "timeline.place").unwrap();
    let schema = offered.schema.unwrap();
    assert!(schema["duration"]["description"].as_str().unwrap().contains("Without it the clip goes to the item's end"), "{schema}");
    let place = |doc: &mut FilmDocument, item: &Value, more: Value| {
        let mut params = json!({ "item": format!("item:{item}"), "track": track, "start": 0 });
        params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let placed = doc.execute_as("timeline.place", params, &Origin::agent("agent:test")).unwrap_or_else(|error| panic!("{error}"));
        let id = placed["ids"][0].as_str().unwrap().strip_prefix("clip:").unwrap().parse::<u64>().unwrap();
        let seen = doc.inspect().unwrap();
        let tracks = seen["sequence"]["video"].as_array().unwrap().clone();
        let clip = tracks.iter().flat_map(|t| t["items"].as_array().unwrap()).find(|clip| clip["clip"] == id).unwrap().clone();
        (clip["sourceIn"].as_i64().unwrap() / SECOND, clip["duration"].as_i64().unwrap() / SECOND)
    };
    assert_eq!(place(&mut doc, &matte, json!({})), (0, 10), "the whole item");
    assert_eq!(place(&mut doc, &matte, json!({ "duration": 2 * SECOND })), (0, 2));
    assert_eq!(place(&mut doc, &matte, json!({ "sourceIn": 3 * SECOND })), (3, 7), "from there to its end");
    assert_eq!(place(&mut doc, &sub, json!({})), (2, 2), "a subclip's range");
}

/// The item's end is exclusive. No part of the red clip on V1 should be replaced or
/// shifted by the engine's minimum one-frame length when there is nothing left to place.
#[test]
fn an_empty_source_range_cannot_overwrite_or_insert_a_frame() {
    const SECOND: i64 = 254_016_000_000;
    let mut doc = film();
    run(&mut doc, "sequence.settings", json!({ "fps": 24 }));
    let matte = run(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": "#00FF00"}, "duration": 10 * SECOND }))["item"].clone();
    let sub = run(&mut doc, "clip.makeSubclip", json!({ "id": matte, "start": 2 * SECOND, "end": 4 * SECOND }))["item"].clone();
    run(&mut doc, "project.setMarks", json!({ "id": matte, "markIn": 5 * SECOND, "markOut": 7 * SECOND }));
    let seen = doc.agent_inspect().unwrap();
    let track = &seen["sequences"][0]["tracks"].as_array().unwrap().iter().find(|t| t["label"] == "V1").unwrap()["id"];
    let agent = Origin::agent("agent:test");
    let history = run(&mut doc, "history.list", json!({}));
    let saved = doc.save(None).unwrap();
    for (item, from) in [(&sub, 4), (&sub, 5), (&sub, 1), (&matte, 10), (&matte, 11)] {
        for insert in [false, true] {
            let params = json!({ "item": format!("item:{item}"), "track": track, "start": 0, "sourceIn": from * SECOND, "insert": insert });
            let why = doc.execute_as("timeline.place", params, &agent).expect_err("placed an empty source range");
            assert!(why.contains("sourceIn"), "{why}");
            assert_eq!(doc.agent_inspect().unwrap(), seen);
            assert_eq!(run(&mut doc, "history.list", json!({})), history);
            assert_eq!(doc.save(None).unwrap(), saved);
        }
    }

    let params = json!({ "item": format!("item:{sub}"), "track": track, "start": 0, "sourceIn": 3 * SECOND });
    let placed = doc.execute_as("timeline.place", params, &agent).unwrap();
    assert_eq!(placed["duration"], SECOND, "one second remains in the subclip");
}

/// An adjustment layer and a matte without a length end too: after what the editor places of them.
#[test]
fn an_empty_range_of_an_adjustment_layer_or_an_endless_matte_places_nothing() {
    const SECOND: i64 = 254_016_000_000;
    let mut doc = film();
    run(&mut doc, "sequence.settings", json!({ "fps": 24 }));
    let layer = run(&mut doc, "item.newAdjustmentLayer", json!({}))["item"].clone();
    let matte = run(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": "#00FF00"} }))["item"].clone();
    let seen = doc.agent_inspect().unwrap();
    let track = |label: &str| {
        let tracks = seen["sequences"][0]["tracks"].as_array().unwrap();
        tracks.iter().find(|t| t["label"] == label).unwrap()["id"].clone()
    };
    let (occupied, free) = (track("V1"), track("V2"));
    let agent = Origin::agent("agent:test");
    let place = |doc: &mut FilmDocument, item: &Value, track: &Value, more: Value| {
        let mut params = json!({ "item": format!("item:{item}"), "track": track, "start": 0 });
        params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        doc.execute_as("timeline.place", params, &agent)
    };
    for item in [&layer, &matte] {
        let whole = place(&mut doc, item, &free, json!({})).unwrap()["duration"].as_i64().unwrap();
        assert_eq!(whole % SECOND, 0, "a whole number of seconds");
        let history = run(&mut doc, "history.list", json!({}));
        let saved = doc.save(None).unwrap();
        for from in [whole, whole + SECOND] {
            for insert in [false, true] {
                let why = place(&mut doc, item, &occupied, json!({ "sourceIn": from, "insert": insert })).expect_err("placed an empty source range");
                assert!(why.contains("sourceIn"), "{why}");
                assert_eq!(run(&mut doc, "history.list", json!({})), history);
                assert_eq!(doc.save(None).unwrap(), saved, "a refused placement changed the film");
            }
        }
        // what is left of it can be placed
        let rest = place(&mut doc, item, &free, json!({ "sourceIn": whole - SECOND })).unwrap();
        assert_eq!(rest["duration"], SECOND);
    }
    // the parameter says so to the agent
    let offered = doc.agent_commands().into_iter().find(|command| command.id == "timeline.place").unwrap();
    let description = offered.schema.unwrap()["sourceIn"]["description"].as_str().unwrap().to_owned();
    assert!(description.contains("Without `duration` it lies before the item's end"), "{description}");
}
