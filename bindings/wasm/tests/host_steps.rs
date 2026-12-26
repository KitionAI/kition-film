//! A host's steps through the tools (`origin: "system"`) are in the form `film_commands` lists, as
//! an agent's are, on a closed project and on an open one (agent-interface R16), and the project is
//! summed up by what is in it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_film_engine::Origin;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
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
