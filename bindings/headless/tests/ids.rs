//! One id space: the object model, receipts and `others` name a project's
//! items, tracks, clips and transitions by the typed ids `film_inspect` lists and the agent's
//! commands take (KitObjectModel OM9 tool ids with their prefix, `clip:9`; the project hands every
//! number out from one counter), stored in the `.kfilm` file, so they survive saving, reopening, and another
//! program rewriting the file. A change inside a clip (an effect's parameter, a keyframe) is told
//! as a change of the clip at a path; a ripple edit names every clip whose start moved.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::*;
use kition_kits::tools::CallOptions;
use serde_json::{Value, json};

/// The object model's ids for V1's clips, read by following the sequence's item (its tool id is
/// the id `film_inspect` lists) to its sequence, its first video track and that track's clips.
async fn model_clip_ids(f: &Fixture) -> Vec<String> {
    let (sequence, _) = f.inspect().await;
    let item = load(f, &sequence_id(sequence["id"].as_u64().unwrap())).await;
    let seq = load(f, &id_text(&item["fields"]["sequence"]).unwrap()).await;
    let track = load(f, &id_text(&seq["fields"]["videoTracks"][0]).unwrap()).await;
    track["fields"]["clips"].as_array().unwrap().iter().map(|id| id_text(id).unwrap()).collect()
}

/// One object as `film_query` answers it.
async fn load(f: &Fixture, id: &str) -> Value {
    let answer = f.ok("query", json!({ "objects": [id] })).await;
    answer["objects"][0].clone()
}

/// The ids of the clips a change list names.
fn clips_in(list: &Value) -> Vec<String> {
    let mut found: Vec<String> =
        list.as_array().into_iter().flatten().filter(|item| item["type"] == "Clip").filter_map(|item| id_text(&item["id"])).collect();
    found.sort();
    found
}

/// The ids `film_inspect` lists are the ids `film_query` answers for the same objects: a clip
/// `clip:9` is the object `clip:9`, of type `Clip`; its track and the sequence's item likewise.
#[tokio::test(flavor = "multi_thread")]
async fn the_object_model_names_objects_by_the_ids_inspect_lists() {
    let f = Fixture::new(3);
    let (sequence, _) = f.inspect().await;
    let clips: Vec<String> = v1(&sequence).iter().map(|id| clip_id(*id)).collect();
    assert_eq!(model_clip_ids(&f).await, clips);
    let track = format!("track:{}", sequence["video"][0]["id"].as_u64().unwrap());
    let loaded = load(&f, &track).await;
    assert_eq!((id_text(&loaded["id"]), loaded["type"].as_str()), (Some(track.clone()), Some("Track")), "{loaded}");
    let item = item_id(sequence["video"][0]["items"][0]["item"].as_u64().unwrap());
    let loaded = load(&f, &item).await;
    assert_eq!((id_text(&loaded["id"]), loaded["type"].as_str()), (Some(item.clone()), Some("Item")), "{loaded}");
    f.shutdown().await;
}

/// The ids survive saving and reopening the file, and another program rewriting it.
#[tokio::test(flavor = "multi_thread")]
async fn ids_survive_a_save_a_reopen_and_another_program_rewriting_the_file() {
    let f = Fixture::new(3);
    let before = model_clip_ids(&f).await;
    let (sequence, _) = f.inspect().await;
    f.ok("run", json!({ "steps": [set_opacity(v1(&sequence)[1], 0.4)] })).await;
    let bytes = std::fs::read(f.file()).unwrap();
    f.shutdown().await;
    let g = Fixture::from_bytes(&bytes, CallOptions::default());
    assert_eq!(model_clip_ids(&g).await, before, "after a reopen");
    rewrite(&g.file(), |project| project.name = "Renamed elsewhere".to_owned());
    assert_eq!(model_clip_ids(&g).await, before, "after another program rewrote the file");
    g.shutdown().await;
}

/// A receipt names a clip's effect parameter change under the clip, by its id, at the path to the
/// effect's parameters; a keyframe added there is told the same way.
#[tokio::test(flavor = "multi_thread")]
async fn a_receipt_names_an_effect_or_keyframe_change_under_its_clip() {
    let f = Fixture::new(3);
    let (sequence, _) = f.inspect().await;
    let clip = v1(&sequence)[1];
    let ran = f.ok("run", json!({ "steps": [set_opacity(clip, 0.5)] })).await;
    let changed = &ran["changes"]["changed"];
    assert_eq!(ids(changed), [clip_id(clip)], "{ran}");
    let told = entry(changed, &clip_id(clip));
    assert_eq!(told["type"], "Clip", "{ran}");
    assert_eq!(told["fields"], json!(["effects.1.params.opacity.value.value"]), "{ran}");
    for list in ["created", "moved", "deleted"] {
        assert!(ids(&ran["changes"][list]).is_empty(), "{ran}");
    }
    println!("receipt of one opacity change: {} bytes", ran["changes"].to_string().len());
    let keyed = f
        .ok("run", json!({ "steps": [{ "command": "effect.setParam", "params": { "id": clip_id(clip), "effect": 1, "param": "opacity", "keys": [{ "time": 1.5, "value": 0.2 }] } }] }))
        .await;
    assert_eq!(ids(&keyed["changes"]["changed"]), [clip_id(clip)], "{keyed}");
    assert_eq!(entry(&keyed["changes"]["changed"], &clip_id(clip))["fields"], json!(["effects.1.params.opacity.keyframes"]), "{keyed}");
    f.shutdown().await;
}

/// The clips of a track are listed in time order: a clip inserted before others is created at its
/// place in time, and a ripple names every later clip whose start moved, by id, with its start
/// before and after. Prints the receipt's size for a 5-clip and a 200-clip sequence.
#[tokio::test(flavor = "multi_thread")]
async fn a_ripple_delete_names_every_clip_whose_start_moved() {
    for clips in [5usize, 200] {
        let f = Fixture::new(clips);
        let (sequence, _) = f.inspect().await;
        let ids_before = v1(&sequence);
        let first = ids_before[0];
        let ran = f
            .ok("run", json!({ "changes": "all", "steps": [{ "command": "edit.delete", "params": { "ids": [clip_id(first)], "ripple": true } }] }))
            .await;
        let changes = &ran["changes"];
        assert_eq!(ids(&changes["deleted"]), [clip_id(first)], "{changes}");
        let moved = clips_in(&changes["changed"]);
        let mut later: Vec<String> = ids_before[1..].iter().map(|id| clip_id(*id)).collect();
        later.sort();
        assert_eq!(moved, later, "every later clip, and only them");
        for id in &ids_before[1..] {
            let told = entry(&changes["changed"], &clip_id(*id));
            assert_eq!(told["fields"], json!(["start"]), "{told}");
            let edit = &told["edits"][0];
            // A receipt's times are the agent's seconds.
            let (before, after): (f64, f64) = (edit["before"].as_f64().unwrap(), edit["after"].as_f64().unwrap());
            assert!((before - after - 1.0).abs() < 1e-9, "{told}");
        }
        assert!(ids(&changes["moved"]).is_empty(), "no clip changed its place among the others: {changes}");
        let all = changes.to_string().len();
        let capped =
            f.ok("run", json!({ "steps": [{ "command": "edit.delete", "params": { "ids": [clip_id(ids_before[1])], "ripple": true } }] })).await;
        println!(
            "ripple delete of the first of {clips} clips: receipt {all} bytes with changes: \"all\" ({} changed); default cap {} bytes (truncated {})",
            changes["changed"].as_array().unwrap().len(),
            capped["changes"].to_string().len(),
            capped["changes"]["truncated"]
        );
        f.shutdown().await;
    }
}

/// A time an agent reads (a JSON number of seconds) in ticks, the nearest tick, as Kition reads it.
fn ticks_of_seconds(seconds: &Value) -> i64 {
    (seconds.as_f64().unwrap_or_else(|| panic!("a time in seconds: {seconds}")) * SECOND as f64).round() as i64
}

/// A clip placed before the others with a ripple insert is created where it is in time, at index 0
/// of its track's clips, and every clip after it is named with its new start.
#[tokio::test(flavor = "multi_thread")]
async fn a_ripple_insert_creates_the_clip_at_its_place_in_time() {
    let f = Fixture::new(4);
    let (sequence, _) = f.inspect().await;
    let item = item_id(&sequence["video"][0]["items"][2]["item"]);
    let v1_track = f.track("V1").await;
    let ran = f
        .ok("run", json!({ "steps": [{ "command": "timeline.place", "params": { "item": item, "track": v1_track, "start": 0, "insert": true } }] }))
        .await;
    let changes = &ran["changes"];
    let created = changes["created"].as_array().unwrap();
    let clip = created.iter().find(|object| object["type"] == "Clip").unwrap_or_else(|| panic!("{changes}"));
    assert_eq!(clip["at"]["field"], "clips", "{changes}");
    assert_eq!(clip["at"]["index"], 0, "{changes}");
    let (after, _) = f.inspect().await;
    assert_eq!(clip["id"], json!(clip_id(v1(&after)[0])), "named by the id inspect lists, the typed id an agent writes");
    // The four clips after it moved later by its duration: one footprint,
    // and each by name with `changes: "all"`. The receipt's times are the agent's seconds, each the
    // sequence's duration as inspected before and after (in ticks).
    let edit = &changes["changed"][0]["edits"][0];
    assert_eq!(
        changes["changed"],
        json!([{
            "id": sequence_id(&sequence["id"]), "type":"Item", "fields":["sequence.duration"],
            "edits":[{"field":"sequence.duration","before":edit["before"],"after":edit["after"]}]
        }]),
        "{changes}"
    );
    assert_eq!(
        (ticks_of_seconds(&edit["before"]), ticks_of_seconds(&edit["after"])),
        (sequence["duration"].as_i64().unwrap(), after["duration"].as_i64().unwrap()),
        "{changes}"
    );
    let print = &changes["footprint"][0];
    assert_eq!(
        (print["field"].clone(), print["from"].clone(), print["count"].clone(), print["shift"]["field"].clone()),
        (json!("clips"), json!(1), json!(4), json!("start")),
        "{changes}"
    );
    let undone = f.ok("run", json!({ "steps": [{ "command": "edit.undo" }] })).await;
    assert!(undone["changes"].is_object(), "{undone}");
    let ran = f
        .ok(
            "run",
            json!({ "changes": "all", "steps": [{ "command": "timeline.place", "params": { "item": item, "track": v1_track, "start": 0, "insert": true } }] }),
        )
        .await;
    let moved = clips_in(&ran["changes"]["changed"]);
    let mut later: Vec<String> = v1(&sequence).iter().map(|id| clip_id(*id)).collect();
    later.sort();
    assert_eq!(moved, later, "{}", ran["changes"]);
    f.shutdown().await;
}

/// The name of V1 in the file.
async fn first_track(f: &Fixture) -> Value {
    f.inspect().await.0["video"][0]["name"].clone()
}

/// A run that fails part way takes back its own steps, and leaves the agent the steps of the runs
/// before it to undo.
// regressions/issue-failed-run-drops-undo
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_run_leaves_the_agent_its_undo_steps() {
    let f = Fixture::new(1);
    let was = first_track(&f).await;
    let track = f.track("V1").await;
    let clip = v1(&f.inspect().await.0)[0];
    let name = |name: &str| json!({ "command": "timeline.setTrack", "params": { "ids": [track], "name": name } });
    f.ok("run", json!({ "steps": [name("First")] })).await;
    let nothing = json!({ "command": "effect.setParam", "params": { "id": clip_id(clip), "effect": 1, "param": "nosuch", "value": 1 } });
    let refused = f.refused("run", json!({ "steps": [name("Second"), nothing] })).await;
    assert_eq!(refused["rolledBack"].as_array().map(Vec::len), Some(1), "{refused}");
    assert_eq!(first_track(&f).await, "First");
    f.ok("run", json!({ "steps": [{ "command": "edit.undo", "params": {} }] })).await;
    assert_eq!(first_track(&f).await, was, "the run before the failed one is undone");
    f.shutdown().await;
}

/// A run's `target` naming a part (a sequence by its item id) puts the step in that part's context
/// (`at.part`), a form closed to an agent: every command names its objects by id. The run is
/// refused, saying so, and the file stays as it was. The step context is tested on the editor's
/// path (wasm `tests/context.rs`).
#[tokio::test(flavor = "multi_thread")]
async fn a_run_target_naming_a_part_is_refused_for_an_agent() {
    let f = Fixture::new(2);
    let (sequence, _) = f.inspect().await;
    let id = sequence["id"].as_u64().unwrap();
    let clip = v1(&sequence)[1];
    let saved = std::fs::read(f.file()).unwrap();
    let refused = f
        .refused(
            "run",
            json!({ "target": { "sequence": id }, "steps": [{ "command": "clip.set", "params": { "ids": [clip_id(clip)], "enabled": false } }] }),
        )
        .await;
    // Refused by Kition before the kit (`agent.on: "none"`), naming the command's own parameters.
    assert_eq!(refused["error"]["code"], "invalid-params", "{refused}");
    assert!(
        refused["error"]["message"].as_str().unwrap().contains(
            "`target` is not taken: the kit has no parts and takes no run context, and `clip.set` names what it acts on in its own `params`"
        ),
        "{refused}"
    );
    assert_eq!(std::fs::read(f.file()).unwrap(), saved, "a refused run leaves the file as it was");
    f.shutdown().await;
}

/// What the object model answers for a type that names no tool id field is never an engine id:
/// an effect is told under its clip, never by an object id of its own; every id is a typed tool id.
#[tokio::test(flavor = "multi_thread")]
async fn no_receipt_names_an_object_id_minted_on_a_read() {
    let f = Fixture::new(2);
    let (sequence, _) = f.inspect().await;
    let ran = f.ok("run", json!({ "steps": [set_opacity(v1(&sequence)[0], 0.1), { "command": "clip.set", "params": { "ids": [clip_id(v1(&sequence)[1])], "enabled": false } }] })).await;
    for list in ["created", "changed", "moved", "deleted"] {
        for id in ids(&ran["changes"][list]) {
            let typed =
                id.split_once(':').is_some_and(|(kind, n)| ["clip", "track", "item", "transition"].contains(&kind) && n.parse::<u64>().is_ok());
            assert!(typed, "{list} names {id}: {ran}");
        }
    }
    let _: Value = ran;
    f.shutdown().await;
}

/// A tool id is the typed id in receipts and `others`, as `film_inspect` lists it and every command
/// takes it; `on` takes it as a number or as a numeric string, which names
/// the same clip, and so does a command's own id parameter (`clip: "9"`
/// reaches the engine as 9).
#[tokio::test(flavor = "multi_thread")]
async fn a_tool_id_written_as_a_string_is_taken_in_on_and_in_a_clip_parameter() {
    let f = Fixture::new(2);
    let (sequence, _) = f.inspect().await;
    let clip = clip_id(v1(&sequence)[1]);
    let step = json!({ "command": "effect.setParam", "params": { "id": clip, "effect": 1, "param": "opacity", "value": 0.25 } });
    let ran = f.ok("run", json!({ "steps": [step] })).await;
    assert_eq!(ran["changes"]["changed"][0]["id"], json!(clip_id(v1(&sequence)[1])), "{ran}");
    assert_eq!(opacity_on_disk(&f.file(), v1(&sequence)[1]), 0.25, "{ran}");
    let ran = f.ok("run", json!({ "steps": [{ "command": "clip.set", "params": { "ids": [clip], "enabled": false } }] })).await;
    assert_eq!(ran["changes"]["changed"][0]["id"], json!(clip_id(v1(&sequence)[1])), "{ran}");
    f.shutdown().await;
}

/// A sequence marker has no tool id (a `Marker` in the sequence's `markers` list): adding one is
/// told as a change of the sequence's item, at `sequence.markers` and the new marker's place in it
/// (`sequence.markers.0`), with no marker before and the new one after.
#[tokio::test(flavor = "multi_thread")]
async fn a_marker_is_told_under_its_sequences_item() {
    let f = Fixture::new(2);
    let (sequence, _) = f.inspect().await;
    let number = sequence["id"].as_u64().unwrap();
    let item = sequence_id(number);
    let ran =
        f.ok("run", json!({ "steps": [{ "command": "marker.add", "params": { "sequence": format!("sequence:{number}"), "start": 1.5 } }] })).await;
    assert_eq!(ids(&ran["changes"]["changed"]), std::slice::from_ref(&item), "{ran}");
    let told = entry(&ran["changes"]["changed"], &item);
    assert_eq!((told["type"].as_str(), told["fields"].clone()), (Some("Item"), json!(["sequence.markers", "sequence.markers.0"])), "{ran}");
    let edit = &told["edits"][0];
    assert_eq!((edit["field"].as_str(), &edit["before"]), (Some("sequence.markers.0"), &Value::Null), "{ran}");
    assert_eq!(edit["after"]["kind"], json!("comment"), "the new marker: {ran}");
    f.shutdown().await;
}

/// A step's `at.part` names a sequence other than the open one by its item id: a razor cut there
/// at `at.time`, the open sequence left open (the guide's example 4).
#[tokio::test(flavor = "multi_thread")]
async fn a_step_cuts_another_sequence_named_in_at_part() {
    let f = Fixture::new(2);
    let (main, _) = f.inspect().await;
    let made = f.ok("run", json!({ "steps": [{ "command": "sequence.new", "params": { "name": "Other", "width": 320, "height": 180 } }] })).await;
    let other: u64 = made["changes"]["created"]
        .as_array()
        .unwrap()
        .iter()
        .find(|object| object["type"] == "Item")
        .and_then(|object| object["id"].as_str()?.strip_prefix("sequence:")?.parse::<u64>().ok())
        .unwrap_or_else(|| panic!("{made}"));
    let item = item_id(&main["video"][0]["items"][0]["item"]);
    // The other sequence's V1, by the id the agent reads (a step names its track, no `at.part`).
    let (details, _) = f.read().await;
    let sequences = details["sequences"].as_array().unwrap();
    let theirs = sequences.iter().find(|s| s["id"] == json!(format!("sequence:{other}"))).unwrap_or_else(|| panic!("{details}"));
    let track = theirs["tracks"].as_array().unwrap().iter().find(|t| t["label"] == "V1").unwrap()["id"].clone();
    f.ok("run", json!({ "steps": [{ "command": "timeline.place", "params": { "item": item, "track": track, "start": 0 } }] })).await;
    let ran = f.ok("run", json!({ "steps": [{ "command": "timeline.razor", "params": { "id": track, "time": 0.5 } }] })).await;
    // The agent's razor answers the clips that start at the cut (`{ids, time}`), one per cut.
    assert_eq!(ran["completed"][0]["result"]["ids"].as_array().map(Vec::len), Some(1), "{ran}");
    let (open, _) = f.inspect().await;
    assert_eq!(open["id"], main["id"], "the open sequence is put back");
    assert_eq!(v1(&open).len(), 2, "the open sequence is not cut");
    f.shutdown().await;
}

/// The receipt of a ripple delete of the first clip, by default (the clips after it stated once,
/// `footprint`) and with `changes: "all"` (each by name), on 5 and 200 clips. Printed sizes; the
/// footprint asserted.
#[tokio::test(flavor = "multi_thread")]
async fn a_ripple_delete_receipt_states_the_shift_once() {
    for clips in [5usize, 200] {
        let mut sizes = Vec::new();
        for changes in [json!("summary"), json!("all")] {
            let f = Fixture::new(clips);
            let (sequence, _) = f.inspect().await;
            let first = v1(&sequence)[0];
            let ran = f
                .ok(
                    "run",
                    json!({ "changes": changes, "steps": [{ "command": "edit.delete", "params": { "ids": [clip_id(first)], "ripple": true } }] }),
                )
                .await;
            if changes == "summary" {
                let print = &ran["changes"]["footprint"][0];
                assert_eq!(
                    (print["from"].clone(), print["count"].clone(), print["shift"]["field"].clone()),
                    (json!(0), json!(clips - 1), json!("start")),
                    "{ran}"
                );
            } else {
                assert!(ran["changes"].get("footprint").is_none_or(Value::is_null), "{ran}");
                assert_eq!(clips_in(&ran["changes"]["changed"]).len(), clips - 1, "{ran}");
            }
            sizes.push(ran["changes"].to_string().len());
            f.shutdown().await;
        }
        println!("receipt of a ripple delete of the first of {clips} clips: default {} bytes, changes \"all\" {} bytes", sizes[0], sizes[1]);
    }
}

/// Every integer parameter whose name or description says it is an id is a target, an object
/// parameter or a place (kition-sdk `testing::check_id_params`): a whole
/// number elsewhere names no object, and a write over a colleague's change of it would apply.
#[test]
fn every_integer_id_parameter_is_marked() {
    let doc = <kition_film_kit::FilmDocument as kition_kit::KitDocument>::open(FILE, &project(2)).unwrap();
    let commands = kition_kit::KitDocument::commands(&doc);
    if let Err(problems) = kition_kit::testing::check_id_params(&commands, ALLOWED_IDS) {
        panic!("{} unmarked:\n{}", problems.len(), problems.join("\n"));
    }
}

/// Integer parameters whose words say id but that name no object of the object model, each with why.
const ALLOWED_IDS: &[(&str, &str)] = &[
    // A search bin is a `SearchBin` in Project.searchBins, without a tool id: `under` holds it by its `id`.
    ("project.searchBinItems", "bin"),
    ("project.editSearchBin", "bin"),
    ("project.deleteSearchBin", "bin"),
    // A render job of the session: not in the file.
    ("job.cancel", "job"),
    // A marker is a `Marker` in the sequence's `markers` list, without a tool id; the kit's premise holds it in the sequence's item.
    ("marker.edit", "marker"),
    // A caption track is a `CaptionTrack` in the sequence's `captionTracks` list, without a tool id: no object to hold.
    ("caption.deleteTrack", "track"),
    ("caption.setTrack", "track"),
    ("caption.setStyle", "track"),
    ("caption.showActiveOnly", "track"),
    ("caption.export", "track"),
    ("caption.list", "track"),
    // A caption is an item of a caption track's json, no tool id; the kit's premise holds it in the sequence's item.
    ("caption.split", "caption"),
    ("caption.setText", "caption"),
    ("caption.setTimes", "caption"),
    ("caption.trim", "caption"),
    ("caption.goTo", "caption"),
    // A keyboard shortcut's command: the editor's settings, not the file.
    ("shortcut.get", "command"),
    ("shortcut.set", "command"),
    ("shortcut.clear", "command"),
    // An entry of the export queue: the session's, not in the file.
    ("export.queue.cancel", "id"),
    ("export.queue.retry", "id"),
    ("export.queue.remove", "id"),
    ("export.queue.move", "id"),
    // An event counter: a number of events seen, no object.
    ("event.list", "since"),
];

/// The object model's schema gives kition-sdk's kit-env (and any reader) the kit's words:
/// a clip is named by its name (`"label": "props.name"`), its times are
/// shown as times (`"display": { "kind": "time" }` in ticks per second), and an item's `kind`,
/// whose change remakes the item, is no field to sample (`"sample": false`).
#[tokio::test(flavor = "multi_thread")]
async fn the_object_model_says_how_its_objects_are_named_and_shown() {
    let f = Fixture::new(2);
    let described = f.ok("query", json!({ "describe": "*" })).await;
    let text = described.to_string();
    let types = &described["describe"]["types"];
    assert_eq!(types["Clip"]["label"], "props.name", "{text}");
    for field in ["start", "duration", "sourceIn"] {
        assert_eq!(types["Clip"]["fields"][field]["display"], json!({ "kind": "time", "perSecond": SECOND }), "{field}: {text}");
    }
    assert_eq!(types["Item"]["fields"]["kind"]["sample"], false, "{text}");
    f.shutdown().await;
}
