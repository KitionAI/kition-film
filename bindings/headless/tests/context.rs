//! `kition-film` served headless keeps the editing session (the playhead, the timeline selection,
//! the open sequence, the session's path and revision) out of what an agent reads of the project
//! (`view.describe`, the `film_inspect` details), and sets the editor state one call reads and puts
//! it back through the Kit Process Protocol's `context.get`, `context.set` and `context.restore`
//! (section 7a), so nothing an agent does depends on or leaves behind the editor's playhead,
//! active sequence, track targets or selection.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kition_film_kit::FilmDocument;
use kition_headless::{Headless, HostFolder, KitInfo};
use kition_kit::KitDocument;
use kition_kit_server::protocol::Origin;
use kition_kit_server::{KitBackend, OpenRequest};
use serde_json::{Map, Value, json};

fn params(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// The headless kit as the `kition-film` executable makes it.
fn kit() -> Headless<FilmDocument> {
    // As the executable's main sets it up: the process serves agents (a process-wide flag, set
    // here by every test of this file alike).
    kition_film_kit::serve_agents();
    let info = KitInfo::from_manifest(include_str!("../../../kit.json"), kition_film_kit::files::AGENT_FILE_COMMANDS, kition_film_kit::EDITOR_STATE)
        .unwrap();
    Headless::<FilmDocument>::with_kdm_state_port(info)
}

/// A workspace holding `Edit.kfilm`: a 320 x 180 sequence with a red matte (0-2 s, its opacity
/// keyframed from 0 to 1 s) and a blue one (2-4 s) on V1; the kit opens it.
fn open(name: &str) -> (Headless<FilmDocument>, String, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("kition-film-context-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let mut doc = FilmDocument::create("Edit.kfilm", 320, 180).unwrap();
    let mut clips = Vec::new();
    for (color, seconds) in [("#ff0000", 0), ("#0000ff", 2)] {
        let matte = doc.execute("item.newColorMatte", json!({ "color": {"rgb": color}, "duration": 508032000000_i64 })).unwrap();
        clips.push(
            doc.execute("timeline.place", json!({ "item": matte["item"], "track": "V1", "time": i64::from(seconds) * 254_016_000_000 })).unwrap()["clips"][0]
                .clone(),
        );
    }
    for (value, seconds) in [(0.0, 0), (1.0, 1)] {
        doc.execute(
            "effect.setParam",
            json!({ "clip": clips[0], "effect": "opacity", "param": "opacity", "value": value, "time": i64::from(seconds) * 254_016_000_000 }),
        )
        .unwrap();
    }
    std::fs::write(root.join("Edit.kfilm"), doc.save(None).unwrap()).unwrap();
    let mut kit = kit();
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("Edit.kfilm").unwrap(), read_only: false, create: None }).unwrap().id;
    (kit, id, root)
}

/// V1's clips in the agent's read (`items` and `sequences`, typed ids, seconds) that `describe` gives.
fn v1_clips(read: &Value) -> Vec<Value> {
    let tracks = read["sequences"][0]["tracks"].as_array().unwrap_or_else(|| panic!("no sequence: {read}"));
    let v1 = tracks.iter().find(|track| track["label"] == "V1").unwrap_or_else(|| panic!("no V1: {read}"));
    v1["clips"].as_array().unwrap().clone()
}

/// The number of a typed id (`clip:9` is 9), as the editor's commands take it.
fn number(typed: &Value) -> Value {
    let text = typed.as_str().unwrap_or_else(|| panic!("a typed id: {typed}"));
    json!(text.split_once(':').unwrap().1.parse::<u64>().unwrap())
}

fn run(kit: &mut Headless<FilmDocument>, id: &str, command: &str, value: Value, origin: Origin) -> Value {
    kit.execute(id, command, params(value), origin).unwrap_or_else(|error| panic!("{command}: {error:?}")).result.unwrap_or(Value::Null)
}

/// Every place `EDITOR_STATE` names is in what the kit's `inspect()` answers and in no part of what
/// an agent reads; a keyframe's `time` and the title safe area, which are the document's, are.
#[test]
fn what_an_agent_reads_leaves_out_exactly_the_declared_editor_state() {
    let (mut kit, id, root) = open("declared");
    let inspected = kit.describe(&id).unwrap().state;
    let mut doc = FilmDocument::create("Edit.kfilm", 320, 180).unwrap();
    doc.execute("playhead.set", json!({ "time": 0 })).unwrap();
    let full = doc.inspect().unwrap();
    for pointer in kition_film_kit::EDITOR_STATE {
        assert!(full.pointer(pointer).is_some(), "{pointer} names nothing in inspect(): {full}");
        assert!(Value::Object(inspected.clone()).pointer(pointer).is_none(), "{pointer} is the editor's, not the document's");
    }
    // The agent's read: V1's first clip, its effects (Motion 0, Opacity 1), times in ticks as the
    // kit answers them (Kition gives the agent seconds, by `agent.details`).
    let read = Value::Object(inspected.clone());
    let keyframes = &v1_clips(&read)[0]["effects"][1]["opacity"]["keys"];
    assert_eq!(keyframes[1]["time"], json!(254_016_000_000_i64), "a keyframe's time is the document's: {keyframes}");
    assert!(read["project"]["safeAreas"]["title"].is_object(), "the title safe area is the document's: {}", read["project"]);
    let _ = std::fs::remove_dir_all(root);
}

/// A person moving the playhead, selecting clips, loading the Source monitor or opening another
/// sequence's playhead changes nothing an agent reads of the project.
#[test]
fn the_editors_state_changes_nothing_an_agent_reads() {
    let (mut kit, id, root) = open("unchanged");
    let before = kit.describe(&id).unwrap().state;
    let blue = v1_clips(&Value::Object(before.clone()))[1].clone();
    let (clip, item) = (number(&blue["id"]), number(&blue["item"]));
    run(&mut kit, &id, "playhead.set", json!({ "time": 762048000000_i64 }), Origin::User);
    run(&mut kit, &id, "timeline.select", json!({ "clips": [clip] }), Origin::User);
    run(&mut kit, &id, "source.open", json!({ "id": item }), Origin::User);
    assert_eq!(kit.describe(&id).unwrap().state, before, "the editor's state changed what the agent reads of the project");
    let _ = std::fs::remove_dir_all(root);
}

/// The editor state as `context.get` answers it, and the playhead and selection a person sees.
fn editor(kit: &mut Headless<FilmDocument>, id: &str) -> (Value, Value) {
    let inspected = kit.context_get(id).unwrap();
    (inspected["playheads"].clone(), inspected["selection"].clone())
}

/// Through the Kit Process Protocol's `context.set` and `context.restore`: neither request is an
/// edit, nor changes what the agent reads, and afterwards the playhead and the selection are what
/// the person left. An agent's step in such a context (`on`, `at.time`) is a form closed to agents:
/// the step that names its clip only through the context is refused, naming the agent's form
/// (`timeline.razor {id, time}`), and the project and the file stay as they were. The step context is tested on the editor's path (wasm `tests/context.rs`).
#[test]
fn an_agents_step_in_a_context_is_refused() {
    let (mut kit, id, root) = open("requests");
    let described = kit.describe(&id).unwrap().state;
    let clips = v1_clips(&Value::Object(described.clone()));
    let (red, blue) = (number(&clips[0]["id"]), number(&clips[1]["id"]));
    run(&mut kit, &id, "playhead.set", json!({ "time": 254016000000_i64 }), Origin::User);
    run(&mut kit, &id, "timeline.select", json!({ "clips": [red] }), Origin::User);
    let before = editor(&mut kit, &id);
    let saved = kit.context_get(&id).unwrap();
    kit.context_set(&id, &params(json!({ "time": 3.5, "on": [blue] }))).unwrap();
    assert!(!kit.document(&id).unwrap().dirty, "setting the context is no edit");
    assert_eq!(kit.describe(&id).unwrap().state, described, "setting the context changed what the agent reads");
    let file = std::fs::read(root.join("Edit.kfilm")).unwrap();
    let error = format!("{:?}", kit.execute(&id, "timeline.razor", params(json!({ "clip": blue })), Origin::Agent).unwrap_err());
    assert!(error.contains("invalid_params") && error.contains("write it as timeline.razor {id, time}"), "{error}");
    assert!(!kit.document(&id).unwrap().dirty, "a refused step is no edit");
    assert_eq!(kit.describe(&id).unwrap().state, described, "a refused step changed the project");
    assert_eq!(std::fs::read(root.join("Edit.kfilm")).unwrap(), file, "a refused step leaves the file as it was");
    kit.context_restore(&id, &saved).unwrap();
    assert_eq!(editor(&mut kit, &id), before);
    let _ = std::fs::remove_dir_all(root);
}

/// An id, sequence or time the project lacks is `invalid_params`, saying what is valid.
#[test]
fn what_the_project_lacks_is_invalid_params() {
    let (mut kit, id, root) = open("refused");
    let before = kit.context_get(&id).unwrap();
    for (context, says) in [
        (json!({ "on": [9_999] }), "film_inspect"),
        (json!({ "time": 60 }), "from 0 to 4.002 s"),
        (json!({ "part": { "sequence": 9_999 } }), "its sequences are"),
        (json!({ "part": { "slide": 1 } }), "this kit's parts are sequences"),
    ] {
        let error = format!("{:?}", kit.context_set(&id, &params(context.clone())).unwrap_err());
        assert!(error.contains("invalid_params") && error.contains(says), "{context}: {error}");
    }
    assert_eq!(kit.context_get(&id).unwrap(), before, "a refused context changes nothing");
    let _ = std::fs::remove_dir_all(root);
}

/// The agent's command list says what each command acts on and reads (`x-khp-role`,
/// `x-khp-reads`, Kit Process Protocol section 6): the agent's `timeline.razor` names its clip or
/// track and its time and reads no editor state; `clip.enable` and `timeline.nudgeRight`, which act
/// on the selection and the playhead, are the editor's: not listed to an agent, and refused. What
/// the editor's commands act on and read is asserted on the editor's path (wasm `tests/context.rs`
/// `commands_declare_what_they_act_on_and_read`).
#[test]
fn the_agent_sees_its_commands_read_no_editor_state() {
    let (mut kit, id, root) = open("schemas");
    let commands = kit.agent_commands(Some(&id)).unwrap();
    let listed = |wanted: &str| commands.iter().find(|command| command.id == wanted).map(|command| command.params.clone());
    let razor = listed("timeline.razor").expect("the agent's razor is listed");
    assert!(razor["x-khp-reads"].as_array().is_none_or(Vec::is_empty), "the agent's razor reads no editor state: {razor}");
    for closed in ["clip.enable", "timeline.nudgeRight"] {
        assert!(listed(closed).is_none(), "{closed} is listed to an agent");
        let refused = format!("{:?}", kit.execute(&id, closed, params(json!({})), Origin::Agent).unwrap_err());
        assert!(refused.contains("is the editor's, not an agent's command"), "{closed}: {refused}");
    }
    let _ = std::fs::remove_dir_all(root);
}
