//! What a call needs of what it acts on (kition-sdk `Under::premises`, film's `kition_film_engine::premise`): for each command family whose premise
//! the kit narrows, a colleague's change inside the premise refuses the agent's write with `basis`,
//! and one outside it does not. The fixture is `outside.rs`'s: one-second colour mattes end to end
//! on V1, and a colleague's program that edits the `.kfilm` file directly.
//!
//! Tests whose names say `wrongly` pin an outcome that is wrong today (what is wanted is in their
//! comment), so that fixing it fails them.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::*;
use serde_json::{Value, json};

const CLIPS: usize = 8;

/// The colleague's ripple insert of a one-second clip at 0 s on V1: every clip after it moves.
fn ripple_insert(sequence: &Value) -> (&'static str, Value) {
    ("timeline.place", json!({ "item": sequence["video"][0]["items"][0]["item"], "track": "V1", "time": 0, "insert": true }))
}

/// Clip `id` as a new engine reads the file.
fn clip_on_disk(file: &std::path::Path, id: u64) -> Value {
    let doc = <kition_film_kit::FilmDocument as kition_kit::KitDocument>::open(FILE, &std::fs::read(file).unwrap()).unwrap();
    let seen = kition_kit::KitDocument::inspect(&doc).unwrap();
    seen["sequence"]["video"][0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|clip| clip["clip"] == id)
        .cloned()
        .unwrap_or_else(|| panic!("no clip {id}"))
}

/// The source time of the first keyframe of clip `id`'s opacity, as the file stores it (the
/// `mediaTime` the keyframe commands take).
fn first_key(file: &std::path::Path, id: u64) -> i64 {
    let loaded = kdm_model::file::decode(&std::fs::read(file).unwrap()).unwrap();
    let found = loaded
        .project
        .sequences()
        .find_map(|item| loaded.project.sequence(item.id)?.find_item(kition_film_project::ClipId(id)).map(|(_, clip)| clip.clone()));
    let clip = found.unwrap_or_else(|| panic!("no clip {id}"));
    let opacity = clip.effects.iter().find(|effect| effect.effect == "opacity").unwrap();
    opacity.params["opacity"].keyframes[0].time.0
}

/// A colleague's change outside the open sequence: another project item renamed.
fn rename_another_item(sequence: &Value) -> (&'static str, Value) {
    ("clip.rename", json!({ "id": sequence["video"][0]["items"][7]["item"], "name": "Elsewhere" }))
}

/// The sequence's markers as a new engine reads the file: (id, name).
fn markers_on_disk(file: &std::path::Path) -> Vec<(u64, String)> {
    let doc = <kition_film_kit::FilmDocument as kition_kit::KitDocument>::open(FILE, &std::fs::read(file).unwrap()).unwrap();
    let seen = kition_kit::KitDocument::inspect(&doc).unwrap();
    seen["sequence"]["markers"]
        .as_array()
        .unwrap_or_else(|| panic!("markers: {}", seen["sequence"]))
        .iter()
        .map(|marker| (marker["id"].as_u64().unwrap(), marker["name"].as_str().unwrap_or_default().to_owned()))
        .collect()
}

/// `effect.setParam` by clip id with no time, on a clip with no keyframe, needs the clip's effects
/// and no position (`s3a` in `outside.rs`: a ripple insert before it applies). On a clip whose
/// opacity is animated it keys the value at the clip's source time under the playhead, which the
/// insert moved: refused as `relocated`. (The scratch recipe stated no position for both: applied.)
#[tokio::test(flavor = "multi_thread")]
async fn an_effect_parameter_by_id_on_an_animated_clip_after_a_ripple_insert_is_refused() {
    let f = Fixture::new(CLIPS);
    let (sequence, _) = f.inspect().await;
    let mine = v1(&sequence)[2];
    f.colleague(&[("effect.setParam", json!({ "clip": mine, "effect": "opacity", "param": "opacity", "value": 0.8, "time": 635040000000_i64 }))]);
    let (sequence, basis) = f.inspect().await;
    f.colleague(&[ripple_insert(&sequence)]);
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({ "basis": basis, "steps": [set_opacity(mine, 0.5)] })).await;
    assert_conflict(&refused, &clip_id(mine), "relocated");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    f.shutdown().await;
}

/// Inside the premise: the colleague changes another parameter of the target's effects (its
/// blend mode is no opacity, but `effects` is the premise): refused as `changed`.
#[tokio::test(flavor = "multi_thread")]
async fn an_effect_parameter_by_id_after_a_change_of_its_effects_is_refused() {
    let f = Fixture::new(CLIPS);
    let (sequence, basis) = f.inspect().await;
    let mine = v1(&sequence)[2];
    f.colleague(&[opacity(mine, 0.3)]);
    let refused = f.refused("run", json!({ "basis": basis, "steps": [set_opacity(mine, 0.5)] })).await;
    assert_conflict(&refused, &clip_id(mine), "changed");
    assert_eq!(opacity_on_disk(&f.file(), mine), 0.3, "the colleague's value kept");
    f.shutdown().await;
}

/// A keyframe edit by `mediaTime` (`effect.setKeyframe`) is the editor's: its premise is
/// `parameters_compare.rs`'s (row `effect.setKeyframe`/`media-key`) and that after a move it finds
/// the key by its source time and sets it is asserted on the editor's path (wasm
/// `closed_commands_editor_path.rs` `a_keyframe_edit_by_media_time_after_a_move_sets_the_key_it_names`).
/// After a ripple insert before the clip, or a change of its keys, the agent's step is refused as
/// the editor's, naming the kept way, and nothing is written.
#[tokio::test(flavor = "multi_thread")]
async fn a_keyframe_edit_by_media_time_is_refused_for_an_agent() {
    for change in ["ripple insert", "their key"] {
        let f = Fixture::new(CLIPS);
        let (sequence, _) = f.inspect().await;
        let mine = v1(&sequence)[2];
        f.colleague(&[("effect.setParam", json!({ "clip": mine, "effect": "opacity", "param": "opacity", "value": 0.8, "time": 635040000000_i64 }))]);
        let key = first_key(&f.file(), mine);
        let (sequence, basis) = f.inspect().await;
        let theirs = match change {
            "ripple insert" => ripple_insert(&sequence),
            _ => ("effect.setParam", json!({ "clip": mine, "effect": "opacity", "param": "opacity", "value": 0.1, "time": 698544000000_i64 })),
        };
        f.colleague(&[theirs]);
        let step = json!({ "command": "effect.setKeyframe", "params": { "clip": mine, "effect": "opacity", "param": "opacity", "mediaTime": key, "value": 0.4 } });
        refused_for_an_agent(&f, &basis, json!([step]), "unknown-command", "effect.setParam {id, effect, param, value | keys}").await;
        f.shutdown().await;
    }
}

/// `clip.enable` needs each clip's enabled switch and `link`, and its linked clips' too, and no
/// position. Outside: the colleague changes the clip's opacity or moves it (a ripple insert):
/// applied. Inside: the colleague links another clip to it (which `clip.enable` would switch too,
/// and whose state decides on or off): refused as `changed`.
#[tokio::test(flavor = "multi_thread")]
async fn enabling_a_clip_needs_its_switch_and_its_links_alone() {
    for change in ["opacity", "ripple insert", "link"] {
        let f = Fixture::new(CLIPS);
        let (sequence, basis) = f.inspect().await;
        let clips = v1(&sequence);
        let mine = clips[2];
        let theirs = match change {
            "opacity" => opacity(mine, 0.3),
            "ripple insert" => ripple_insert(&sequence),
            _ => ("clip.link", json!({ "clips": [mine, clips[5]] })),
        };
        f.colleague(&[theirs]);
        let step = json!({ "command": "clip.set", "params": { "ids": [clip_id(mine)], "enabled": false } });
        let answer = f.call("run", json!({ "basis": basis, "steps": [step] })).await;
        match change {
            "link" => {
                let refused = answer.expect_err(change);
                assert_conflict(&refused, &clip_id(mine), "changed");
            }
            _ => {
                answer.unwrap_or_else(|error| panic!("{change}: {error}"));
                assert_eq!(clip_on_disk(&f.file(), mine)["enabled"], false, "{change}");
            }
        }
        f.shutdown().await;
    }
}

/// `clip.rename` needs the clip's name alone: after the colleague's opacity change it applies,
/// after the colleague renamed it it is refused as `changed`.
#[tokio::test(flavor = "multi_thread")]
async fn renaming_a_clip_needs_its_name_alone() {
    for change in ["opacity", "rename"] {
        let f = Fixture::new(CLIPS);
        let (sequence, basis) = f.inspect().await;
        let mine = v1(&sequence)[2];
        let theirs = match change {
            "opacity" => opacity(mine, 0.3),
            _ => ("clip.rename", json!({ "clip": mine, "name": "Theirs" })),
        };
        f.colleague(&[theirs]);
        let step = json!({ "command": "clip.set", "params": { "ids": [clip_id(mine)], "name": "Mine" } });
        let answer = f.call("run", json!({ "basis": basis, "steps": [step] })).await;
        match change {
            "rename" => {
                assert_conflict(&answer.expect_err(change), &clip_id(mine), "changed");
            }
            _ => {
                answer.unwrap_or_else(|error| panic!("{change}: {error}"));
                assert_eq!(clip_on_disk(&f.file(), mine)["name"], "Mine", "{change}");
            }
        }
        f.shutdown().await;
    }
}

/// `move_captions` (edit/src/captions.rs:177-219) consumes caption
/// timing and lock eligibility. Another caption's text is preserved independently.
/// A change to unrelated text does not conflict: the move applies with exact movement and
/// preserves the colleague's content.
#[tokio::test(flavor = "multi_thread")]
async fn moving_a_caption_needs_the_caption_tracks() {
    for change in ["another caption", "another project item"] {
        let f = Fixture::new(CLIPS);
        let made = f.colleague(&[
            ("caption.add", json!({ "text": "first", "time": 254016000000_i64 })),
            ("caption.add", json!({ "text": "second", "time": 1524096000000_i64 })),
        ]);
        let (mine, other) = (made[0]["caption"].as_u64().unwrap(), made[1]["caption"].as_u64().unwrap());
        let (sequence, basis) = f.inspect().await;
        let item = sequence["id"].as_u64().unwrap();
        let theirs = match change {
            "another caption" => ("caption.setText", json!({ "caption": other, "text": "theirs" })),
            _ => rename_another_item(&sequence),
        };
        f.colleague(&[theirs]);
        let before = kdm_model::file::decode(&std::fs::read(f.file()).unwrap()).unwrap();
        let before_sequence = before.project.sequence(kition_film_project::ItemId(item)).unwrap();
        let mut expected_mine = before_sequence.find_caption(kition_film_project::ClipId(mine)).unwrap().1.clone();
        expected_mine.start += before_sequence.settings.frame_rate.tick_of(2);
        let expected_other = before_sequence.find_caption(kition_film_project::ClipId(other)).unwrap().1.clone();
        // Two frames later: the caption's new start in seconds (it lands on that frame).
        let start = expected_mine.start.0 as f64 / SECOND as f64;
        let step = json!({ "command": "caption.set", "params": { "id": format!("caption:{mine}"), "start": start } });
        let answer = f.call("run", json!({ "basis": basis, "steps": [step] })).await;
        answer.unwrap_or_else(|error| panic!("{change}: {error}"));
        let after = kdm_model::file::decode(&std::fs::read(f.file()).unwrap()).unwrap();
        let after_sequence = after.project.sequence(kition_film_project::ItemId(item)).unwrap();
        assert_eq!(after_sequence.find_caption(kition_film_project::ClipId(mine)).unwrap().1, &expected_mine, "{change}: exact two-frame move");
        assert_eq!(
            after_sequence.find_caption(kition_film_project::ClipId(other)).unwrap().1,
            &expected_other,
            "{change}: colleague's caption preserved"
        );
        f.shutdown().await;
    }
}

/// A marker has no tool id: `marker.edit` needs its marker in the sequence's item
/// (`sequence.markers.<i>`). After the colleague renamed that marker it is refused as `changed`,
/// their name kept; after the colleague renamed another marker it applies. (Before: no premise,
/// the colleague's name overwritten. A caption had this protection from the scratch recipe; a
/// marker now has it too.)
#[tokio::test(flavor = "multi_thread")]
async fn editing_a_marker_needs_that_marker() {
    for change in ["that marker", "another marker"] {
        let f = Fixture::new(CLIPS);
        let made = f.colleague(&[("marker.add", json!({ "time": 254016000000_i64 })), ("marker.add", json!({ "time": 1270080000000_i64 }))]);
        let (mine, other) = (made[0]["marker"].as_u64().unwrap_or_else(|| panic!("{made:?}")), made[1]["marker"].as_u64().unwrap());
        let (sequence, basis) = f.inspect().await;
        let item = sequence["id"].as_u64().unwrap();
        let named = if change == "that marker" { mine } else { other };
        f.colleague(&[("marker.edit", json!({ "marker": named, "name": "Theirs" }))]);
        let step = json!({ "command": "marker.edit", "params": { "id": format!("marker:{mine}"), "name": "Mine" } });
        let answer = f.call("run", json!({ "basis": basis, "steps": [step] })).await;
        let names = |file: &std::path::Path| markers_on_disk(file).into_iter().find(|(id, _)| *id == mine).map(|(_, name)| name);
        match change {
            "that marker" => {
                assert_conflict(&answer.expect_err(change), &sequence_id(item), "changed");
                assert_eq!(names(&f.file()).as_deref(), Some("Theirs"));
            }
            _ => {
                answer.unwrap_or_else(|error| panic!("{change}: {error}"));
                assert_eq!(names(&f.file()).as_deref(), Some("Mine"));
            }
        }
        f.shutdown().await;
    }
}

/// The agent's run of `steps` with `basis` is refused with `code`, its message naming the kept way
/// (`kept`), and the file is as it was.
async fn refused_for_an_agent(f: &Fixture, basis: &str, steps: Value, code: &str, kept: &str) {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({ "basis": basis, "steps": steps })).await;
    assert_eq!(refused["error"]["code"], code, "{refused}");
    assert!(refused["error"]["message"].as_str().is_some_and(|message| message.contains(kept)), "names {kept:?}: {refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
}

/// Add Edit to All Tracks (its premise, the captions under its time, is
/// `cuts_compare.rs`'s on the editor's path) is the editor's: after the colleague added a caption
/// at its time, or renamed another project item, the agent's step is refused as the editor's,
/// naming the kept way, and nothing is written.
#[tokio::test(flavor = "multi_thread")]
async fn add_edit_to_all_tracks_is_refused_for_an_agent() {
    for change in ["caption there", "another project item"] {
        let f = Fixture::new(CLIPS);
        let (sequence, basis) = f.inspect().await;
        let theirs = match change {
            "caption there" => ("caption.add", json!({ "text": "theirs", "time": 508032000000_i64 })),
            _ => rename_another_item(&sequence),
        };
        f.colleague(&[theirs]);
        let step = json!({ "command": "sequence.addEditAllTracks" });
        refused_for_an_agent(&f, &basis, json!([step]), "unknown-command", "timeline.razor {id, time} cuts").await;
        f.shutdown().await;
    }
}

/// Place Clip with `snap: "markers"` (its premise, the sequence's markers, is
/// `placement_compare.rs`'s on the editor's path) is the editor's form: an agent places at the
/// `start` it gives. After each of the colleague's changes (a marker near the time, one far from
/// it, another project item renamed, a caption elsewhere), the agent's `timeline.place` with
/// `snap` is refused as invalid, naming the parameters it takes, and nothing is written.
#[tokio::test(flavor = "multi_thread")]
async fn place_clip_with_snap_is_refused_for_an_agent() {
    for change in ["marker near", "marker far", "another project item", "caption elsewhere"] {
        let f = Fixture::new(CLIPS);
        let (sequence, _) = f.inspect().await;
        f.colleague(&[("marker.add", json!({ "time": 3810240000000_i64 }))]);
        let (_, basis) = f.inspect().await;
        let track = f.track("V1").await;
        f.colleague(&[match change {
            "marker near" => ("marker.add", json!({ "time": 2548627200000_i64 })),
            "marker far" => ("marker.add", json!({ "time": 3937248000000_i64 })),
            "caption elsewhere" => ("caption.add", json!({ "text": "theirs", "time": 508032000000_i64 })),
            _ => rename_another_item(&sequence),
        }]);
        let step = json!({ "command": "timeline.place", "params": { "item": item_id(&sequence["video"][0]["items"][1]["item"]), "track": track, "start": 10, "snap": "markers" } });
        refused_for_an_agent(
            &f,
            &basis,
            json!([step]),
            "invalid-params",
            "has no parameter `snap` (it takes `duration`, `insert`, `item`, `sourceIn`, `start`, `track`); write it as timeline.place {",
        )
        .await;
        f.shutdown().await;
    }
}

/// Place Clip's project item is a premise of its own (a whole number in `item`, every field):
/// after the colleague renamed the item it places, refused as `changed`.
#[tokio::test(flavor = "multi_thread")]
async fn place_clip_after_a_change_of_its_project_item_is_refused() {
    let f = Fixture::new(CLIPS);
    let (sequence, basis) = f.inspect().await;
    let item = sequence["video"][0]["items"][1]["item"].as_u64().unwrap();
    let track = f.track("V1").await;
    f.colleague(&[("clip.rename", json!({ "id": item, "name": "Theirs" }))]);
    let step = json!({ "command": "timeline.place", "params": { "item": item_id(item), "track": track, "start": 10 } });
    let refused = f.refused("run", json!({ "basis": basis, "steps": [step] })).await;
    assert_conflict(&refused, &item_id(item), "changed");
    f.shutdown().await;
}

/// A placed picture's sounds go on the first audio tracks with room for all of them; with none, on new
/// tracks, which are copies of the last one. The colleague turned that track down: the agent's place is
/// refused as `changed`, and the same place applies when the colleague turned down a track above it.
#[tokio::test(flavor = "multi_thread")]
async fn a_place_that_adds_sound_tracks_rests_on_the_track_they_copy() {
    use kition_film_kit::FilmDocument;
    use kition_kit::KitDocument;
    let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
    let tracks = doc.inspect().unwrap()["sequence"]["audio"].as_array().unwrap().len();
    assert!(tracks > 1, "{tracks} audio tracks");
    let music = doc.execute("item.newBarsAndTone", json!({ "duration": SECOND })).unwrap()["item"].clone();
    for n in 1..=tracks {
        doc.execute("timeline.place", json!({ "item": music, "track": format!("A{n}"), "time": 10 * SECOND })).unwrap();
    }
    let recording = doc.execute("item.newBarsAndTone", json!({ "duration": SECOND })).unwrap()["item"].clone();
    doc.execute("clip.audioChannels", json!({ "id": recording, "format": "mono", "clips": [[0], [1]] })).unwrap();
    let bytes = doc.save(None).unwrap();
    for (theirs, refused) in [(tracks, true), (tracks - 1, false)] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, basis) = f.inspect().await;
        let (picture, model) = (f.track("V1").await, f.track(&format!("A{tracks}")).await);
        f.colleague(&[("mixer.setStrip", json!({ "strip": format!("A{theirs}"), "volume": -9 }))]);
        let step = json!({ "command": "timeline.place", "params": { "item": item_id(&recording), "track": picture, "start": 10 } });
        let input = json!({ "basis": basis, "steps": [step] });
        if refused {
            assert_conflict(&f.refused("run", input).await, &model, "changed");
        } else {
            f.ok("run", input).await;
            let seen = FilmDocument::open(FILE, &std::fs::read(f.file()).unwrap()).unwrap().inspect().unwrap();
            assert_eq!(seen["sequence"]["audio"].as_array().unwrap().len(), tracks + 2, "a new track for each sound");
        }
        f.shutdown().await;
    }
}

/// An insert at a cut takes the transition on that cut away. The colleague turned the transition round
/// after the agent read the project: the agent's insert there is refused, naming the transition, and it
/// stays in the file as the colleague left it.
#[tokio::test(flavor = "multi_thread")]
async fn an_insert_rests_on_the_transition_it_takes_away() {
    let mut doc = <kition_film_kit::FilmDocument as kition_kit::KitDocument>::open(FILE, &project(CLIPS)).unwrap();
    let cut = v1(&kition_kit::KitDocument::inspect(&doc).unwrap()["sequence"])[2];
    let fade = json!({ "clip": cut, "edge": "in", "duration": SECOND / 2 });
    kition_kit::KitDocument::execute(&mut doc, "sequence.applyVideoTransition", fade).unwrap();
    let f = Fixture::from_bytes(&kition_kit::KitDocument::save(&doc, None).unwrap(), Default::default());
    let (sequence, basis) = f.inspect().await;
    let id = kition_film_project::ItemId(sequence["id"].as_u64().unwrap());
    let mut held = 0;
    rewrite(&f.file(), |p| {
        let transitions = &mut p.sequence_mut(id).unwrap().video_tracks.iter_mut().find(|t| !t.transitions.is_empty()).unwrap().transitions;
        transitions[0].reverse = true;
        held = transitions[0].id.0;
    });
    let before = std::fs::read(f.file()).unwrap();
    let item = item_id(&sequence["video"][0]["items"][0]["item"]);
    let track = f.track("V1").await;
    let step = json!({ "command": "timeline.place", "params": { "item": item, "track": track, "start": 2, "insert": true } });
    let refused = f.refused("run", json!({ "basis": basis, "steps": [step] })).await;
    assert_conflict(&refused, &format!("transition:{held}"), "changed");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    f.shutdown().await;
}

/// The start of `agent.editorOnly`'s kept way for `clip.automateToSequence`.
const AUTOMATE_KEPT_WAY: &str = "nothing in the agent's set";

/// Automate to Sequence (its premise, the time its overwrite covers, is `placement_compare.rs`'s
/// on the editor's path) is the editor's. The colleague places a clip at 10 s on V1; the agent's
/// overwrite there by items with `basis` is refused as the editor's, naming the kept way, nothing
/// is written and the colleague's clip is kept.
#[tokio::test(flavor = "multi_thread")]
async fn automate_to_sequence_by_items_is_refused_for_an_agent() {
    let f = Fixture::new(CLIPS);
    let (sequence, basis) = f.inspect().await;
    let item = sequence["video"][0]["items"][1]["item"].as_u64().unwrap();
    f.colleague(&[("timeline.place", json!({ "item": sequence["video"][0]["items"][2]["item"], "track": "V1", "time": 2540160000000_i64 }))]);
    let theirs = v1_on_disk(&f.file()).into_iter().find(|(_, start, _)| *start == 10 * SECOND).unwrap().0;
    let step = json!({ "command": "clip.automateToSequence", "params": { "items": [item], "method": "overwrite" } });
    refused_for_an_agent(&f, &basis, json!([step]), "unknown-command", AUTOMATE_KEPT_WAY).await;
    assert!(v1_on_disk(&f.file()).iter().any(|(id, _, _)| *id == theirs), "the colleague's clip kept");
    f.shutdown().await;
}

/// A caption's text and a marker are held by their ids (`…captions[id=…]`, `sequence.markers[id=…]`,
/// kition-sdk selectors), not by their index, which others' saves shift. The agent edits
/// the caption at 5 s (or the marker at 5 s) with `basis`:
/// - the colleague adds one at 1 s, before it (it moves from index 0 to 1, unchanged): applied;
/// - the colleague changes it, then in a second save adds one at 1 s: refused as `changed`, the
///   colleague's text or name kept.
#[tokio::test(flavor = "multi_thread")]
async fn a_caption_or_marker_is_held_by_its_id_across_others_saves() {
    for write in ["caption", "marker"] {
        for change in ["one added before it", "it changed, then one added before it"] {
            let f = Fixture::new(CLIPS);
            let add = |seconds: i64| match write {
                "caption" => ("caption.add", json!({ "text": "added", "time": seconds * 254_016_000_000 })),
                _ => ("marker.add", json!({ "time": seconds * 254_016_000_000 })),
            };
            let made = f.colleague(&[add(5)]);
            let mine = made[0][write].as_u64().unwrap_or_else(|| panic!("{made:?}"));
            let (sequence, basis) = f.inspect().await;
            let item = sequence["id"].as_u64().unwrap();
            if change.starts_with("it changed") {
                f.colleague(&[match write {
                    "caption" => ("caption.setText", json!({ "caption": mine, "text": "Theirs" })),
                    _ => ("marker.edit", json!({ "marker": mine, "name": "Theirs" })),
                }]);
            }
            f.colleague(&[add(1)]);
            let step = match write {
                "caption" => json!({ "command": "caption.set", "params": { "id": format!("caption:{mine}"), "text": "Mine" } }),
                _ => json!({ "command": "marker.edit", "params": { "id": format!("marker:{mine}"), "name": "Mine" } }),
            };
            let answer = f.call("run", json!({ "basis": basis, "steps": [step] })).await;
            // The sequence (its markers) and its captions as a new engine lists them.
            let doc = |file: &std::path::Path| {
                let mut doc = <kition_film_kit::FilmDocument as kition_kit::KitDocument>::open(FILE, &std::fs::read(file).unwrap()).unwrap();
                let captions = kition_kit::KitDocument::execute(&mut doc, "caption.list", json!({})).unwrap();
                format!("{} {captions}", kition_kit::KitDocument::inspect(&doc).unwrap())
            };
            if change.starts_with("it changed") {
                let refused = answer.unwrap_err();
                assert_conflict(&refused, &sequence_id(item), "changed");
                let now = doc(&f.file());
                assert!(now.contains("Theirs") && !now.contains("Mine"), "{write}, {change}: the colleague's kept");
            } else {
                answer.unwrap_or_else(|error| panic!("{write}, {change}: {error}"));
                assert!(doc(&f.file()).contains("Mine"), "{write}, {change}: written");
            }
            f.shutdown().await;
        }
    }
}

/// Automate to Sequence's overwrite (sequential from the playhead, or at unnumbered markers) is
/// the editor's: its premises are `placement_compare.rs`'s
/// (`placements_compare_named_default_auto_source_and_automation_layouts`) and that a sequential
/// overwrite at 10 s leaves a clip at 30 s is asserted on the editor's path (wasm
/// `closed_commands_editor_path.rs` `a_sequential_overwrite_at_ten_seconds_leaves_the_clip_at_thirty_seconds`).
/// After the colleague put a clip at 30 s or at a marker, the agent's step is refused as the
/// editor's, naming the kept way, and nothing is written.
#[tokio::test(flavor = "multi_thread")]
async fn automate_to_sequence_overwrite_is_refused_for_an_agent() {
    for case in ["sequentially, a clip after", "at markers, a clip at one"] {
        let f = Fixture::new(CLIPS);
        if case.starts_with("at markers") {
            f.colleague(&[("marker.add", json!({ "time": 3048192000000_i64 }))]);
        }
        let (sequence, basis) = f.inspect().await;
        let item = sequence["video"][0]["items"][1]["item"].as_u64().unwrap();
        let seconds = if case.starts_with("at markers") { 12 } else { 30 };
        f.colleague(&[(
            "timeline.place",
            json!({ "item": sequence["video"][0]["items"][2]["item"], "track": "V1", "time": seconds * 254_016_000_000 }),
        )]);
        let theirs = v1_on_disk(&f.file()).into_iter().find(|(_, start, _)| *start == seconds * SECOND).unwrap().0;
        let step = if case.starts_with("sequentially") {
            json!({ "command": "clip.automateToSequence", "params": { "items": [item], "method": "overwrite" } })
        } else {
            json!({ "command": "clip.automateToSequence", "params": { "items": [item], "method": "overwrite", "placement": "unnumberedMarkers" } })
        };
        refused_for_an_agent(&f, &basis, json!([step]), "unknown-command", AUTOMATE_KEPT_WAY).await;
        assert!(v1_on_disk(&f.file()).iter().any(|(id, _, _)| *id == theirs), "{case}: the colleague's clip kept");
        f.shutdown().await;
    }
}

/// Automate to Sequence's default `sort` ordering places its items in the bins' order (that order,
/// its premise, is `placement_compare.rs`'s on the editor's path). The command is the editor's:
/// after the colleague moved the first of its items into a new bin, or moved an item it does not
/// place, the agent's step is refused as the editor's, naming the kept way, and nothing is
/// written.
#[tokio::test(flavor = "multi_thread")]
async fn automate_by_sort_is_refused_for_an_agent() {
    for change in ["its item moved", "another item moved"] {
        let f = Fixture::new(CLIPS);
        let made = f.colleague(&[("bin.add", json!({ "name": "Later" }))]);
        let bin = made[0]["bin"].as_u64().unwrap();
        let (sequence, basis) = f.inspect().await;
        let items = sequence["video"][0]["items"].as_array().unwrap();
        let (first, second, last) = (items[1]["item"].as_u64().unwrap(), items[2]["item"].as_u64().unwrap(), items[7]["item"].as_u64().unwrap());
        let moved = if change == "its item moved" { first } else { last };
        f.colleague(&[("project.moveToBin", json!({ "items": [moved], "bin": bin }))]);
        let step = json!({ "command": "clip.automateToSequence", "params": { "items": [second, first], "method": "overwrite", "videoTransition": false, "audioTransition": false } });
        refused_for_an_agent(&f, &basis, json!([step]), "unknown-command", AUTOMATE_KEPT_WAY).await;
        f.shutdown().await;
    }
}

/// Apply Video Transition at a time finds its cut on the first targeted lane with a clip edge
/// near the time (its premise, the lanes before its cut, is `transition_creation_compare.rs`'s on
/// the editor's path). The command is the editor's: after the colleague added an empty lane above,
/// or a lane above with a clip starting at that time, the agent's step is refused as the editor's,
/// naming the kept way, and nothing is written.
#[tokio::test(flavor = "multi_thread")]
async fn transition_at_a_time_is_refused_for_an_agent() {
    for change in ["empty lane above", "lane above with a cut there"] {
        let f = Fixture::new(CLIPS);
        let (sequence, basis) = f.inspect().await;
        let id = kition_film_project::ItemId(sequence["id"].as_u64().unwrap());
        rewrite(&f.file(), |p| {
            let fresh = kition_film_project::TrackId(p.alloc_id());
            let clip_id = kition_film_project::ClipId(p.alloc_id());
            let q = p.sequence_mut(id).unwrap();
            let mut lane = q.video_tracks[0].clone();
            lane.id = fresh;
            lane.transitions.clear();
            let mut clip = lane.items[4].clone();
            lane.items.clear();
            if change != "empty lane above" {
                clip.id = clip_id;
                clip.link = None;
                lane.items.push(clip);
            }
            q.video_tracks.insert(0, lane);
        });
        let step = json!({ "command": "sequence.applyVideoTransition", "params": { "duration": {"frames":6} } });
        refused_for_an_agent(&f, &basis, json!([step]), "unknown-command", "transition.add {from?, to?, kind").await;
        f.shutdown().await;
    }
}

/// A caption or a marker has no tool id, so its premise is a path in the sequence's item, naming it
/// by its id (`sequence.captions[id=…]`, `sequence.markers[id=…]`). The
/// colleague changes a clip's opacity (no caption, no marker), and the agent edits a caption's
/// text or a marker's name with `basis`: applied (kition-sdk holds a clip at its path
/// under the item).
#[tokio::test(flavor = "multi_thread")]
async fn a_caption_or_marker_write_applies_after_a_change_of_a_clip() {
    for write in ["caption", "marker"] {
        let f = Fixture::new(CLIPS);
        let made = f.colleague(&[
            ("caption.add", json!({ "text": "first", "time": 254016000000_i64 })),
            ("marker.add", json!({ "time": 1270080000000_i64 })),
        ]);
        let (caption, marker) = (made[0]["caption"].as_u64().unwrap(), made[1]["marker"].as_u64().unwrap());
        let (sequence, basis) = f.inspect().await;
        f.colleague(&[opacity(v1(&sequence)[6], 0.3)]);
        let step = match write {
            "caption" => json!({ "command": "caption.set", "params": { "id": format!("caption:{caption}"), "text": "mine" } }),
            _ => json!({ "command": "marker.edit", "params": { "id": format!("marker:{marker}"), "name": "Mine" } }),
        };
        let ran = f.ok("run", json!({ "basis": basis, "steps": [step] })).await;
        println!("{write} after a clip change: applied, {}", ran["changes"]);
        f.shutdown().await;
    }
}
