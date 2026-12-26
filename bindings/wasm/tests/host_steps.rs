//! A host's steps through the tools (`origin: "system"`) are in the form `film_commands` lists, as
//! an agent's are, on a closed project and on an open one (agent-interface R16), what they change is
//! no one's undo step, and the project is summed up by what is in it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_film_engine::Origin;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use kition_kit::dispatch::in_page;
use kition_kit::testing::check_host_steps;
use serde_json::{Value, json};

/// A second in the ticks a command takes (the kit's tools write them from seconds).
const SECOND: i64 = 254_016_000_000;

fn project() -> FilmDocument {
    FilmDocument::create("promo.kfilm", 64, 36).unwrap()
}

/// The steps of the guide's first `film_run`, with a matte for the picture it imports.
fn steps() -> Value {
    json!([
        { "command": "item.newColorMatte", "as": "card", "params": { "color": { "rgb": "#FF0000" }, "duration": 5 * SECOND } },
        { "command": "timeline.place", "as": "shown", "params": { "item": "$card", "track": "track:1", "start": 0, "duration": 4 * SECOND } },
        { "command": "graphics.add", "params": { "track": "track:2", "start": SECOND / 2, "duration": 3 * SECOND, "layers": [{ "kind": "text", "text": "Opening night", "fontSize": 96 }] } },
        { "command": "marker.add", "params": { "sequence": "sequence:7", "start": 2 * SECOND, "name": "Beat", "color": "rose" } },
    ])
}

fn step(doc: &mut FilmDocument, step: &Value, origin: &Origin) -> Result<Value, String> {
    doc.execute_as(step["command"].as_str().unwrap(), step["params"].clone(), origin)
}

// regressions/issue-host-steps-refused
#[test]
fn a_hosts_steps_run_as_an_agents_do() {
    check_host_steps(&steps(), project, step).unwrap();
}

// regressions/issue-host-steps-refused
#[test]
fn a_hosts_comment_names_clips_as_an_agents_does() {
    let mut steps = steps().as_array().unwrap()[..2].to_vec();
    steps.extend([
        json!({ "command": "comment.add", "params": { "anchor": { "ids": ["$shown"] }, "body": "Longer?" } }),
        json!({ "command": "comment.list", "params": {} }),
    ]);
    check_host_steps(&Value::Array(steps), project, step).unwrap();
}

// regressions/issue-summary-is-a-size
#[test]
fn a_project_is_summed_up_by_what_is_in_it() {
    let mut doc = project();
    assert_eq!(doc.summary(), "empty");
    let agent = Origin::agent("a1");
    let matte = doc.execute_as("item.newColorMatte", json!({ "color": { "rgb": "#FF0000" }, "duration": 5 * SECOND }), &agent).unwrap();
    assert_eq!(doc.summary(), "1 sequence, 0 clips, 0 s");
    let place = json!({ "item": matte["id"], "track": "track:1", "start": 0, "duration": SECOND * 5 / 2 });
    doc.execute_as("timeline.place", place, &agent).unwrap();
    assert_eq!(doc.summary(), "1 sequence, 1 clip, 2.5 s");
    doc.execute_as("sequence.new", json!({ "name": "Teaser" }), &agent).unwrap();
    assert_eq!(doc.summary(), "2 sequences, 1 clip, 2.5 s");
}

/// The names of the open sequence's video tracks, the lowest first.
fn tracks(doc: &mut FilmDocument) -> Vec<String> {
    let sequence = doc.execute("sequence.inspect", json!({})).unwrap();
    sequence["video"].as_array().unwrap().iter().map(|track| track["name"].as_str().unwrap().to_owned()).collect()
}

/// What a host changes is no undo step: the person's Undo and Redo take back and bring again their
/// own steps around it, in the editor's form and in the tools', and what the host wrote stays.
// regressions/issue-host-change-in-persons-undo
#[test]
fn what_a_host_changes_is_no_step_of_anyones_undo() {
    let host = Origin::system("sync");
    for published in [false, true] {
        // Opened from its file: making a project is a step of its own.
        let mut doc = FilmDocument::open("promo.kfilm", &project().save(None).unwrap()).unwrap();
        assert!(!doc.can_undo());
        let made = tracks(&mut doc);
        doc.execute("timeline.setTrack", json!({ "track": "V1", "name": "Picture" })).unwrap();
        doc.execute("timeline.setTrack", json!({ "track": "V2", "name": "Titles" })).unwrap();
        assert!(doc.undo().unwrap().0);
        let step = if published { json!({ "ids": ["track:3"], "name": "Host" }) } else { json!({ "track": "V3", "name": "Host" }) };
        in_page(host.kind, published, || doc.execute_as("timeline.setTrack", step, &host)).unwrap();
        assert_eq!(tracks(&mut doc), ["Picture", made[1].as_str(), "Host"], "published {published}");
        // The person's step undone before it is still theirs to redo.
        assert!(doc.can_redo() && doc.redo().unwrap().0, "published {published}");
        assert_eq!(tracks(&mut doc), ["Picture", "Titles", "Host"]);
        let _ = doc.execute_as("edit.undo", json!({}), &Origin::agent("a1"));
        assert_eq!(tracks(&mut doc), ["Picture", "Titles", "Host"], "an agent has none to take back");
        assert!(doc.undo().unwrap().0 && doc.undo().unwrap().0);
        assert!(!doc.can_undo(), "published {published}");
        assert_eq!(tracks(&mut doc), [made[0].as_str(), made[1].as_str(), "Host"]);
        assert_eq!(doc.kdm_resets(), 0);
    }
}
