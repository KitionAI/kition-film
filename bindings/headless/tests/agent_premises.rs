//! What an agent's write by typed id rests on, through the kits' MCP server's tools on the
//! `kition-film` executable: the agent names objects `clip:<n>`, `track:<n>`, `marker:<n>`, and
//! the guard reads another writer's changes by the object model's tool ids (the bare numbers), so
//! each premise the kit states for the agent's call must name the same number (`agent::premises`).
//!
//! For each kind of object the agent's writes name, with `basis`: (a) another program changes the
//! object the write names, and the write is refused as a conflict naming that object, with the
//! file unchanged; (b) another program changes an unrelated object, and the write applies and the
//! file holds both changes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::*;
use kition_film_project::{ClipId, ItemId, MarkerId, TrackId};
use serde_json::{Value, json};

/// The agent's read (`details`) and its revision.
async fn read(f: &Fixture) -> (Value, String) {
    let seen = f.ok("inspect", json!({})).await;
    (seen["details"].clone(), revision(&seen))
}

/// The number of a typed id (`clip:9` is 9).
fn number(id: &Value) -> u64 {
    id.as_str().and_then(|text| text.split_once(':')).and_then(|(_, n)| n.parse().ok()).unwrap_or_else(|| panic!("a typed id: {id}"))
}

/// The first sequence's track `label` of a read.
fn track<'a>(details: &'a Value, label: &str) -> &'a Value {
    details["sequences"][0]["tracks"].as_array().unwrap().iter().find(|t| t["label"] == label).unwrap_or_else(|| panic!("no {label}: {details}"))
}

fn sequence_id(details: &Value) -> ItemId {
    ItemId(number(&details["sequences"][0]["id"]))
}

/// Renames clip `clip` of `sequence` in the file, as another program.
fn rename_clip(f: &Fixture, sequence: ItemId, clip: u64, name: &str) {
    rewrite(&f.file(), |p| {
        let q = p.sequence_mut(sequence).unwrap();
        let found = q.video_tracks.iter_mut().find_map(|t| t.item_mut(ClipId(clip))).unwrap();
        found.name = name.into();
    });
}

/// The clip `clip`'s name in the file, as a new engine reads it.
fn clip_name_on_disk(f: &Fixture, clip: u64) -> String {
    let opened = kdm_model::file::open_file(&std::fs::read(f.file()).unwrap()).unwrap();
    opened
        .project
        .sequences()
        .find_map(|item| item.as_sequence()?.video_tracks.iter().find_map(|t| t.item(ClipId(clip))).map(|c| c.name.clone()))
        .unwrap()
}

/// The refusal of `steps` with `basis` names `id` by its typed tool id (`clip:9`, the id the guard
/// reads and the agent writes) as a conflict, and the file did not change.
async fn refused_naming(f: &Fixture, basis: &str, steps: Value, id: String) {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({ "basis": basis, "steps": steps })).await;
    assert_eq!(refused["error"]["code"], "conflict", "{refused}");
    let named = refused["conflicts"].as_array().unwrap().iter().any(|conflict| id_text(&conflict["id"]).as_deref() == Some(id.as_str()));
    assert!(named, "the conflict names {id}: {refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "a refused write leaves the file as it was");
}

/// `clip.set` on a clip: refused after another renamed that clip, applied after another renamed
/// another clip.
#[tokio::test(flavor = "multi_thread")]
async fn a_clip_write_rests_on_the_clip_it_names() {
    let f = Fixture::new(4);
    let (details, basis) = read(&f).await;
    let sequence = sequence_id(&details);
    let clips: Vec<u64> = track(&details, "V1")["clips"].as_array().unwrap().iter().map(|c| number(&c["id"])).collect();
    let (mine, theirs) = (clips[1], clips[3]);
    let step = json!([{ "command": "clip.set", "params": { "ids": [format!("clip:{mine}")], "name": "Mine" } }]);

    rename_clip(&f, sequence, mine, "Theirs");
    refused_naming(&f, &basis, step.clone(), format!("clip:{mine}")).await;

    let (_, basis) = read(&f).await;
    rename_clip(&f, sequence, theirs, "Theirs too");
    f.ok("run", json!({ "basis": basis, "steps": step })).await;
    assert_eq!((clip_name_on_disk(&f, mine), clip_name_on_disk(&f, theirs)), ("Mine".to_owned(), "Theirs too".to_owned()));
    f.shutdown().await;
}

/// `effect.setParam` on a clip's opacity: refused after another set that clip's opacity, applied
/// after another set another clip's.
#[tokio::test(flavor = "multi_thread")]
async fn an_effect_write_rests_on_the_clip_it_names() {
    let f = Fixture::new(4);
    let (details, basis) = read(&f).await;
    let v1 = track(&details, "V1");
    let clips: Vec<u64> = v1["clips"].as_array().unwrap().iter().map(|c| number(&c["id"])).collect();
    let (mine, theirs) = (clips[1], clips[3]);
    let effect = v1["clips"][1]["effects"].as_array().unwrap().iter().position(|e| e["kind"] == "opacity").unwrap();
    let step =
        json!([{ "command": "effect.setParam", "params": { "id": format!("clip:{mine}"), "effect": effect, "param": "opacity", "value": 0.5 } }]);

    f.colleague(&[opacity(mine, 0.3)]);
    refused_naming(&f, &basis, step.clone(), format!("clip:{mine}")).await;
    assert_eq!(opacity_on_disk(&f.file(), mine), 0.3);

    let (_, basis) = read(&f).await;
    f.colleague(&[opacity(theirs, 0.3)]);
    f.ok("run", json!({ "basis": basis, "steps": step })).await;
    assert_eq!((opacity_on_disk(&f.file(), mine), opacity_on_disk(&f.file(), theirs)), (0.5, 0.3));
    f.shutdown().await;
}

/// `timeline.trim` of a clip's end: refused after another renamed that clip, applied after
/// another renamed another clip.
#[tokio::test(flavor = "multi_thread")]
async fn a_trim_rests_on_the_clip_it_names() {
    let f = Fixture::new(4);
    let (details, basis) = read(&f).await;
    let sequence = sequence_id(&details);
    let clips: Vec<u64> = track(&details, "V1")["clips"].as_array().unwrap().iter().map(|c| number(&c["id"])).collect();
    let (mine, theirs) = (clips[3], clips[0]);
    let step = json!([{ "command": "timeline.trim", "params": { "id": format!("clip:{mine}"), "edge": "out", "delta": -0.5 } }]);

    rename_clip(&f, sequence, mine, "Theirs");
    refused_naming(&f, &basis, step.clone(), format!("clip:{mine}")).await;

    let (_, basis) = read(&f).await;
    rename_clip(&f, sequence, theirs, "Theirs too");
    f.ok("run", json!({ "basis": basis, "steps": step })).await;
    assert_eq!(clip_name_on_disk(&f, theirs), "Theirs too");
    let (after, _) = read(&f).await;
    assert_eq!(track(&after, "V1")["clips"][3]["duration"], json!(0.5005), "the trim applied (twelve frames at 23.976): {after}");
    f.shutdown().await;
}

/// `timeline.setTrack` locking a track: refused after another locked that track (the member the
/// write sets), applied after another renamed another track.
#[tokio::test(flavor = "multi_thread")]
async fn a_track_write_rests_on_the_track_it_names() {
    let f = Fixture::new(2);
    let (details, basis) = read(&f).await;
    let sequence = sequence_id(&details);
    let (mine, theirs) = (number(&track(&details, "V1")["id"]), number(&track(&details, "A1")["id"]));
    let rename = |id: u64, name: &'static str| {
        rewrite(&f.file(), move |p| {
            let q = p.sequence_mut(sequence).unwrap();
            q.video_tracks.iter_mut().chain(q.audio_tracks.iter_mut()).find(|t| t.id == TrackId(id)).unwrap().name = name.into();
        })
    };
    let step = json!([{ "command": "timeline.setTrack", "params": { "ids": [format!("track:{mine}")], "locked": true } }]);

    rewrite(&f.file(), |p| {
        let q = p.sequence_mut(sequence).unwrap();
        q.video_tracks.iter_mut().chain(q.audio_tracks.iter_mut()).find(|t| t.id == TrackId(mine)).unwrap().locked = true;
    });
    refused_naming(&f, &basis, step.clone(), format!("track:{mine}")).await;
    rewrite(&f.file(), |p| {
        let q = p.sequence_mut(sequence).unwrap();
        q.video_tracks.iter_mut().chain(q.audio_tracks.iter_mut()).find(|t| t.id == TrackId(mine)).unwrap().locked = false;
    });

    let (_, basis) = read(&f).await;
    rename(theirs, "Theirs too");
    f.ok("run", json!({ "basis": basis, "steps": step })).await;
    let (after, _) = read(&f).await;
    assert_eq!((track(&after, "V1")["locked"].clone(), track(&after, "A1")["name"].clone()), (json!(true), json!("Theirs too")), "{after}");
    f.shutdown().await;
}

/// `marker.edit` on a marker (no tool id of its own): refused after another renamed that marker,
/// applied after another renamed a clip.
#[tokio::test(flavor = "multi_thread")]
async fn a_marker_write_rests_on_its_sequences_markers() {
    let f = Fixture::new(2);
    let (details, _) = read(&f).await;
    let sequence = sequence_id(&details);
    f.ok(
        "run",
        json!({ "steps": [{ "command": "marker.add", "params": { "sequence": details["sequences"][0]["id"], "start": 0.5, "name": "Cue" } }] }),
    )
    .await;
    let (details, basis) = read(&f).await;
    let marker = number(&details["sequences"][0]["markers"][0]["id"]);
    let clip = number(&track(&details, "V1")["clips"][0]["id"]);
    let rename = |name: &'static str| {
        rewrite(&f.file(), move |p| {
            p.sequence_mut(sequence).unwrap().markers.iter_mut().find(|m| m.id == MarkerId(marker)).unwrap().name = name.into();
        })
    };
    let step = json!([{ "command": "marker.edit", "params": { "id": format!("marker:{marker}"), "name": "Mine" } }]);

    rename("Theirs");
    // A marker has no tool id of its own: its sequence holds it (`sequence:<n>`).
    refused_naming(&f, &basis, step.clone(), format!("sequence:{}", sequence.0)).await;

    let (_, basis) = read(&f).await;
    rename_clip(&f, sequence, clip, "Theirs too");
    f.ok("run", json!({ "basis": basis, "steps": step })).await;
    let (after, _) = read(&f).await;
    assert_eq!(after["sequences"][0]["markers"][0]["name"], "Mine", "{after}");
    assert_eq!(clip_name_on_disk(&f, clip), "Theirs too");
    f.shutdown().await;
}

/// `sequence.settings` renaming a sequence (a project item of kind `sequence`, whose tool id is
/// `sequence:<n>`): refused after another renamed that sequence, naming `sequence:<n>`; applied
/// after another renamed a clip.
#[tokio::test(flavor = "multi_thread")]
async fn a_sequence_write_rests_on_the_sequence_it_names() {
    let f = Fixture::new(2);
    let (details, basis) = read(&f).await;
    let sequence = sequence_id(&details);
    let clip = number(&track(&details, "V1")["clips"][0]["id"]);
    let rename = |name: &'static str| {
        rewrite(&f.file(), move |p| {
            p.item_mut(sequence).unwrap().name = name.into();
        })
    };
    let step = json!([{ "command": "sequence.settings", "params": { "id": format!("sequence:{}", sequence.0), "name": "Mine" } }]);

    rename("Theirs");
    refused_naming(&f, &basis, step.clone(), format!("sequence:{}", sequence.0)).await;

    let (_, basis) = read(&f).await;
    rename_clip(&f, sequence, clip, "Theirs too");
    f.ok("run", json!({ "basis": basis, "steps": step })).await;
    let (after, _) = read(&f).await;
    assert_eq!(after["sequences"][0]["name"], "Mine", "{after}");
    assert_eq!(clip_name_on_disk(&f, clip), "Theirs too");
    f.shutdown().await;
}

/// `timeline.place` with `insert` on V2 opens its gap on V1 too, where it deletes the dissolve at that
/// time: refused after another made a dissolve longer so that the gap would delete it; applied after
/// another changed a dissolve well before it.
#[tokio::test(flavor = "multi_thread")]
async fn an_insert_rests_on_the_transitions_its_gap_deletes_on_other_tracks() {
    let f = Fixture::new(4);
    let (details, _) = read(&f).await;
    let clips: Vec<Value> = track(&details, "V1")["clips"].as_array().unwrap().iter().map(|c| c["id"].clone()).collect();
    let item = track(&details, "V1")["clips"][0]["item"].clone();
    let dissolve = |from: usize| {
        let params = json!({ "from": clips[from], "to": clips[from + 1], "kind": "crossDissolve", "duration": 0.25 });
        json!({ "command": "transition.add", "params": params })
    };
    f.ok("run", json!({ "steps": [dissolve(0), dissolve(1)] })).await;
    let (details, basis) = read(&f).await;
    let on_v1 = |details: &Value| track(details, "V1")["transitions"].as_array().unwrap().iter().map(|t| number(&t["id"])).collect::<Vec<_>>();
    let [early, late] = on_v1(&details)[..] else { panic!("two dissolves: {details}") };
    let params = json!({ "item": item, "track": track(&details, "V2")["id"], "start": 2.25, "duration": 0.5, "insert": true });
    let step = json!([{ "command": "timeline.place", "params": params }]);
    let longer = |id: u64, ticks: i64| f.colleague(&[("sequence.setTransition", json!({ "transition": id, "duration": ticks }))]);

    longer(late, SECOND);
    refused_naming(&f, &basis, step.clone(), format!("transition:{late}")).await;

    longer(late, SECOND / 4);
    let (_, basis) = read(&f).await;
    longer(early, SECOND / 2);
    f.ok("run", json!({ "basis": basis, "steps": step })).await;
    let (after, _) = read(&f).await;
    assert_eq!(on_v1(&after), [early, late], "both dissolves are before the insert: {after}");
    f.shutdown().await;
}

/// `timeline.place` with `insert` on V2 cuts the clip of V1 in two that plays at that time, and all it
/// holds goes to both halves: refused after another renamed that clip, applied after another renamed one
/// the insert does not cut.
#[tokio::test(flavor = "multi_thread")]
async fn an_insert_rests_on_the_clips_its_gap_cuts_on_other_tracks() {
    let f = Fixture::new(4);
    let (details, basis) = read(&f).await;
    let sequence = sequence_id(&details);
    let clips: Vec<u64> = track(&details, "V1")["clips"].as_array().unwrap().iter().map(|c| number(&c["id"])).collect();
    let item = track(&details, "V1")["clips"][0]["item"].clone();
    let params = json!({ "item": item, "track": track(&details, "V2")["id"], "start": 2.25, "duration": 0.5, "insert": true });
    let step = json!([{ "command": "timeline.place", "params": params }]);

    rename_clip(&f, sequence, clips[2], "Theirs");
    refused_naming(&f, &basis, step.clone(), format!("clip:{}", clips[2])).await;

    let (_, basis) = read(&f).await;
    rename_clip(&f, sequence, clips[0], "Theirs too");
    f.ok("run", json!({ "basis": basis, "steps": step })).await;
    assert_eq!((clip_name_on_disk(&f, clips[2]).as_str(), clip_name_on_disk(&f, clips[0]).as_str()), ("Theirs", "Theirs too"));
    let (after, _) = read(&f).await;
    assert_eq!(track(&after, "V1")["clips"].as_array().unwrap().len(), 5, "the clip at 2.25 s is two: {after}");
    f.shutdown().await;
}

/// `timeline.place` of two sounds on A1 puts the second on A2: refused after another deleted A2, as the sequence
/// would get a new track for it, and applied after another renamed a clip.
#[tokio::test(flavor = "multi_thread")]
async fn a_place_of_two_sounds_rests_on_the_track_after_the_one_it_names() {
    use kition_film_kit::FilmDocument;
    use kition_kit::KitDocument;
    let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
    let sounds = |doc: &FilmDocument| doc.inspect().unwrap()["sequence"]["audio"].as_array().unwrap().len();
    while sounds(&doc) > 2 {
        doc.execute("sequence.deleteTracks", json!({ "audio": "A3" })).unwrap();
    }
    assert_eq!(sounds(&doc), 2);
    let recording = doc.execute("item.newBarsAndTone", json!({ "duration": SECOND })).unwrap()["item"].clone();
    doc.execute("clip.audioChannels", json!({ "id": recording, "format": "mono", "clips": [[0], [1]] })).unwrap();
    let bytes = doc.save(None).unwrap();
    for insert in [false, true] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (details, basis) = read(&f).await;
        let sequence = sequence_id(&details);
        let clip = number(&track(&details, "V1")["clips"][0]["id"]);
        let params = json!({ "item": item_id(&recording), "track": track(&details, "A1")["id"], "start": 5, "insert": insert });
        let step = json!([{ "command": "timeline.place", "params": params }]);

        f.colleague(&[("sequence.deleteTracks", json!({ "audio": "A2" }))]);
        refused_naming(&f, &basis, step.clone(), format!("sequence:{}", sequence.0)).await;

        let (_, basis) = read(&f).await;
        rename_clip(&f, sequence, clip, "Theirs");
        f.ok("run", json!({ "basis": basis, "steps": step })).await;
        assert_eq!(clip_name_on_disk(&f, clip), "Theirs");
        let (after, _) = read(&f).await;
        for label in ["A1", "A2"] {
            assert_eq!(track(&after, label)["clips"].as_array().unwrap().len(), 1, "{label}: {after}");
        }
        f.shutdown().await;
    }
}
