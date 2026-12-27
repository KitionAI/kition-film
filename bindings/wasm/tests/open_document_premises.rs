//! What an agent's step depends on, asked of a project open in the person's editor (`ai/premise`,
//! `kition_kit::premise::read` on the page's engine), is what the headless `kition-film` answers for
//! the same project: every object by its tool id (`clip:9`, `sequence:7`), as the guard reads others'
//! changes. The page answered in the editor's bare numbers, so every run with `basis` on an open
//! project was refused as an internal error.
//!
//! One test in a file of its own: it turns on what this whole process serves.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_film_engine::Origin;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

const SECOND: i64 = 254_016_000_000;

fn agent(doc: &mut FilmDocument, command: &str, params: Value) -> Value {
    doc.execute_as(command, params, &Origin::agent("agent:test")).unwrap_or_else(|error| panic!("{command}: {error}"))
}

/// The track `label` of the project's sequence as an agent reads it.
fn track(doc: &FilmDocument, label: &str) -> Value {
    let read = doc.agent_inspect().unwrap();
    read["sequences"][0]["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|track| track["label"] == label)
        .unwrap_or_else(|| panic!("no {label}: {read}"))
        .clone()
}

/// A film with one of each object an agent names, and a call of every command it is offered.
fn film() -> (FilmDocument, Vec<(&'static str, Value)>) {
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let sound = doc.execute("item.newOfflineFile", json!({ "duration": 8 * SECOND })).unwrap()["item"].clone();
    let sound = json!(format!("item:{sound}"));
    let sequence = doc.agent_inspect().unwrap()["sequences"][0]["id"].clone();
    let (v1, v2, a1) = (track(&doc, "V1")["id"].clone(), track(&doc, "V2")["id"].clone(), track(&doc, "A1")["id"].clone());
    let red = agent(&mut doc, "item.newColorMatte", json!({ "color": { "rgb": "#FF0000" } }))["id"].clone();
    let layers = json!([{ "kind": "text", "text": "Title" }]);
    let mut clips = Vec::new();
    for start in 0..3 {
        let placed = agent(&mut doc, "timeline.place", json!({ "item": red, "track": v1, "start": start * SECOND, "duration": SECOND }));
        clips.push(placed["ids"][0].clone());
    }
    let song = agent(&mut doc, "timeline.place", json!({ "item": sound, "track": a1, "start": 0, "duration": 2 * SECOND }))["ids"][0].clone();
    let title = agent(&mut doc, "graphics.add", json!({ "track": v2, "start": 0, "duration": SECOND, "layers": layers }))["id"].clone();
    let transition = agent(&mut doc, "transition.add", json!({ "to": clips[0], "kind": "crossDissolve" }))["id"].clone();
    let blur = agent(&mut doc, "effect.apply", json!({ "id": clips[2], "effect": { "kind": "gaussianBlur" } }))["effect"].clone();
    let captions = agent(&mut doc, "caption.newTrack", json!({ "sequence": sequence }))["id"].clone();
    let caption = agent(&mut doc, "caption.add", json!({ "track": captions, "text": "Hi", "start": 0, "duration": SECOND }))["id"].clone();
    let marker = agent(&mut doc, "marker.add", json!({ "sequence": sequence, "start": SECOND }))["id"].clone();
    let thread = agent(&mut doc, "comment.add", json!({ "anchor": { "ids": [clips[0]] }, "body": "Look" }));
    let comment = agent(&mut doc, "comment.list", json!({}))["threads"][0]["comments"][0]["id"].clone();
    let calls = vec![
        ("file.import", json!({ "path": "beach.mp4" })),
        ("item.newColorMatte", json!({ "color": { "rgb": "#00FF00" } })),
        ("sequence.new", json!({ "name": "Next" })),
        ("sequence.settings", json!({ "id": sequence, "name": "Cut" })),
        ("sequence.addTracks", json!({ "sequence": sequence, "kind": "video" })),
        ("timeline.setTrack", json!({ "ids": [v1], "name": "Picture" })),
        ("timeline.place", json!({ "item": red, "track": v2, "start": 4 * SECOND, "duration": SECOND, "insert": true })),
        ("timeline.move", json!({ "moves": [{ "id": clips[2], "track": v2, "start": 5 * SECOND }] })),
        ("timeline.trim", json!({ "id": clips[2], "edge": "out", "delta": -SECOND / 2 })),
        ("timeline.razor", json!({ "id": v1, "time": SECOND / 2 })),
        ("clip.set", json!({ "ids": [clips[1], song], "name": "Shot" })),
        ("edit.delete", json!({ "ids": [clips[1]], "ripple": true })),
        ("transition.add", json!({ "from": clips[1], "to": clips[2], "kind": "crossDissolve" })),
        ("transition.set", json!({ "id": transition, "duration": SECOND / 2 })),
        ("effect.apply", json!({ "id": clips[1], "effect": { "kind": "gaussianBlur" } })),
        ("effect.setParam", json!({ "id": clips[1], "effect": 1, "param": "opacity", "value": 0.5 })),
        ("effect.list", json!({})),
        ("effect.remove", json!({ "id": clips[2], "effect": blur })),
        ("graphics.add", json!({ "track": v2, "start": 2 * SECOND, "duration": SECOND, "layers": layers })),
        ("graphics.set", json!({ "id": title, "layers": layers })),
        ("caption.newTrack", json!({ "sequence": sequence })),
        ("caption.add", json!({ "track": captions, "text": "Yes", "start": SECOND, "duration": SECOND })),
        ("caption.set", json!({ "id": caption, "text": "Hello" })),
        ("marker.add", json!({ "sequence": sequence, "start": 2 * SECOND, "name": "Beat" })),
        ("marker.edit", json!({ "id": marker, "name": "Drop" })),
        ("audio.bed", json!({ "sequence": sequence, "item": sound })),
        ("audio.detectBeats", json!({ "id": song })),
        ("sound.phrase", json!({ "sequence": sequence, "preset": "click", "items": { "click": sound }, "start": 0 })),
        ("transition.beatCut", json!({ "sequence": sequence, "onBeat": false })),
        ("timeline.placeMany", json!({ "sequence": sequence, "items": [{ "item": sound, "start": SECOND }] })),
        ("edit.undo", json!({})),
        ("edit.redo", json!({})),
        ("file.properties", json!({})),
        ("font.list", json!({ "system": false })),
        ("file.render", json!({})),
        ("comment.list", json!({})),
        ("comment.add", json!({ "anchor": { "ids": [clips[1]] }, "body": "And this" })),
        ("comment.reply", json!({ "id": thread["id"], "body": "Yes" })),
        ("comment.edit", json!({ "id": comment, "body": "See" })),
        ("comment.resolve", json!({ "id": thread["id"] })),
        ("comment.move", json!({ "id": thread["id"], "anchor": { "ids": [clips[2]] } })),
        ("comment.delete", json!({ "id": comment })),
    ];
    (doc, calls)
}

/// The ids a premise answer names its objects by.
fn named(under: &Value) -> Vec<Value> {
    let list = |member: &str| under[member].as_array().cloned().unwrap_or_default();
    let mut ids = list("objects");
    ids.extend(["premises", "content"].into_iter().flat_map(list).map(|held| held["id"].clone()));
    ids.extend(["within", "orders"].into_iter().flat_map(list).map(|held| held["parent"].clone()).filter(|parent| !parent.is_null()));
    ids.extend(list("orders").iter().flat_map(|order| order["objects"].as_array().cloned().unwrap_or_default()));
    ids
}

/// Everything the guard asks for the calls: what each depends on, what lies where it names a place, and
/// the values derived for the objects.
fn answers(doc: &FilmDocument, calls: &[(&'static str, Value)]) -> Vec<(String, Value)> {
    let read = |method: &str, ask: Value| kition_kit::premise::read(doc, method, &ask).unwrap_or_else(|error| json!({ "refused": error }));
    let objects: Vec<Value> = ["V1", "V2", "A1"]
        .into_iter()
        .map(|label| track(doc, label))
        .flat_map(|track| {
            std::iter::once(track["id"].clone()).chain(track["clips"].as_array().unwrap().iter().map(|clip| clip["id"].clone())).collect::<Vec<_>>()
        })
        .collect();
    let asked: Vec<Value> = objects.iter().map(|id| json!({ "id": id })).collect();
    let mut out = Vec::new();
    for (command, params) in calls {
        let under = read("under", json!({ "command": command, "params": params }));
        for held in under["content"].as_array().into_iter().flatten() {
            let mut ask = held.clone();
            ask["before"] = Value::Null;
            out.push((format!("content of {command}"), read("content", ask)));
        }
        out.push(((*command).to_owned(), under));
        out.push((format!("covered by {command}"), read("covered", json!({ "command": command, "params": params, "objects": asked }))));
    }
    out.push(("derived".to_owned(), read("derived", json!({ "ids": objects, "names": ["metadataVideoReadOnly", "motionScale"] }))));
    out
}

#[test]
fn a_project_open_in_the_editor_answers_an_agents_premises_as_the_headless_kit_does() {
    let (doc, calls) = film();
    let offered: Vec<String> = doc.agent_commands().into_iter().map(|command| command.id).collect();
    let missing: Vec<&String> = offered.iter().filter(|id| !calls.iter().any(|(command, _)| command == id)).collect();
    assert!(missing.is_empty(), "a call of every command an agent is offered: {missing:?}");

    let page = answers(&doc, &calls);
    let of = |command: &str| &page.iter().find(|(what, _)| what == command).unwrap().1;
    for (command, params) in &calls {
        let ids = named(of(command));
        assert!(ids.iter().all(|id| id.as_str().is_some_and(|id| !id.bytes().all(|byte| byte.is_ascii_digit()))), "{command} {params}: {ids:?}");
    }
    // Those a run on an open project was refused for: each names what it depends on.
    for command in ["sequence.settings", "marker.add", "sequence.addTracks", "timeline.place", "audio.bed"] {
        assert!(!named(of(command)).is_empty(), "{command}: {}", of(command));
    }
    // The person's own steps keep the editor's numbers.
    let editors = doc.under("marker.add", &json!({ "time": 0 })).unwrap();
    assert!(serde_json::to_value(editors).is_ok_and(|under| !under.to_string().contains("sequence:")), "the editor's own face is off again");

    kition_film_kit::serve_agents();
    for ((what, page), (_, headless)) in page.iter().zip(answers(&doc, &calls)) {
        assert_eq!(*page, headless, "{what}");
    }
}
