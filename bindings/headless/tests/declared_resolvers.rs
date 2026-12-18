//! Declarations follow the command's actual object resolvers.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// The first 40 characters of what `kit.json` (`agent.editorOnly`) names as the way an agent
/// does what `command`, the editor's, does.
fn kept_way(command: &str) -> String {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    let kept = manifest["agent"]["editorOnly"]
        .get(command)
        .or_else(|| manifest["agent"]["editorOnly"].get(format!("{}.*", command.split('.').next().unwrap_or_default())))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("{command} is not the editor's"));
    kept.chars().take(40).collect()
}

/// An agent's `film_run` of `input` is refused as the editor's command `command`
/// (`unknown-command`), naming the kept way, and the file is unchanged.
async fn refused_for_an_agent(f: &Fixture, input: Value, command: &str) {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", input).await;
    assert_eq!(refused["error"]["code"], "unknown-command", "{command}: {refused}");
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(&kept_way(command)), "{command}: {refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "a refused call leaves the file as it was");
}

#[test]
fn nested_references_and_mixer_names_are_declared() {
    let doc = kition_film_kit::FilmDocument::open(FILE, &project(2)).unwrap();
    let commands = doc.commands();
    for (id, path, ty) in [
        ("timeline.move", "moves[].clip", "Clip"),
        ("timeline.move", "moves[].track", "Track"),
        ("timeline.placeMany", "items[].item", "Item"),
        ("sound.phrase", "items.hit", "Item"),
        ("sound.phrase", "items.transition", "Item"),
        ("mixer.setStrip", "output", "Track"),
        ("mixer.setSend", "target", "Track"),
        ("transition.beatCut", "sfx", "Item"),
        ("sequence.deleteTracks", "video", "Track"),
        ("sequence.deleteTracks", "audio", "Track"),
    ] {
        let command = commands.iter().find(|command| command.id == id).unwrap();
        assert!(command.objects.contains(&path), "{id}.{path}: {:?}", command.objects);
        assert!(command.object_types.iter().any(|(name, types)| *name == path && *types == [ty]), "{id}.{path}");
    }
    for command in &commands {
        for (path, _) in command.object_types {
            let takes_name = (command.id.starts_with("mixer.") && matches!(*path, "strip" | "track" | "target" | "submix" | "output"))
                || (command.id == "audio.voiceover.start" && *path == "track");
            assert_eq!(command.name_params.contains(&(*path, "props.name")), takes_name, "{}.{}", command.id, path);
        }
    }
    assert!(commands.iter().find(|command| command.id == "audio.voiceover.start").unwrap().name_params.contains(&("track", "props.name")));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_nested_move_holds_the_linked_partner_it_moves() {
    for changed in [true, false] {
        let f = Fixture::new(3);
        let (sequence, _) = f.inspect().await;
        let clips = v1(&sequence);
        let track = f.track("V1").await;
        f.colleague(&[("clip.link", json!({"clips": [clips[0], clips[1]]}))]);
        let (_, basis) = f.inspect().await;
        f.colleague(&[opacity(clips[if changed { 1 } else { 2 }], 0.25)]);
        // An agent's move always moves the linked partners with the clip.
        let answer = f
            .call(
                "run",
                json!({"basis": basis, "steps": [{"command": "timeline.move", "params": {
                    "moves": [{"id": clip_id(clips[0]), "track": track, "start": 5}]
                }}]}),
            )
            .await;
        if changed {
            assert_conflict(&answer.expect_err("linked partner changed"), &clip_id(clips[1]), "changed");
        } else {
            answer.unwrap();
        }
        f.shutdown().await;
    }
}

#[test]
fn move_premises_share_the_commands_explicit_link_and_lock_rules() {
    let mut doc = kition_film_kit::FilmDocument::open(FILE, &project(2)).unwrap();
    let sequence = doc.inspect().unwrap()["sequence"].clone();
    let clips = v1(&sequence);
    doc.execute("timeline.move", json!({"moves": [{"clip": clips[1], "track": "V2", "time": SECOND}], "linked": false})).unwrap();
    doc.execute("clip.link", json!({"clips": clips})).unwrap();
    doc.execute("sequence.linkedSelection", json!({"on": false})).unwrap();
    let params = json!({"moves": [{"clip": clips[0], "track": "V1", "time": 5 * SECOND}], "linked": true});
    let under = doc.under("timeline.move", &params).unwrap().unwrap();
    assert!(under.premises.iter().any(|premise| premise.id == clips[1]), "explicit linked: {under:?}");
    doc.execute("sequence.linkedSelection", json!({"on": true})).unwrap();
    doc.execute("timeline.setTrack", json!({"track": "V2", "locked": true})).unwrap();
    let under = doc.under("timeline.move", &params).unwrap().unwrap();
    assert!(!under.premises.iter().any(|premise| premise.id == clips[1]), "locked partner: {under:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn nested_move_holds_the_clip_it_names() {
    for changed in [true, false] {
        let f = Fixture::new(3);
        let track = f.track("V1").await;
        let (sequence, basis) = f.inspect().await;
        let clips = v1(&sequence);
        f.colleague(&[opacity(clips[usize::from(!changed)], 0.25)]);
        // The colour mattes have no linked partners: an agent's (linked) move moves the clip alone.
        let answer = f
            .call(
                "run",
                json!({"basis": basis, "steps": [{"command": "timeline.move", "params": {
                    "moves": [{"id": clip_id(clips[0]), "track": track, "start": 4}]
                }}]}),
            )
            .await;
        if changed {
            assert_conflict(&answer.expect_err("nested clip changed"), &clip_id(clips[0]), "changed");
        } else {
            answer.unwrap();
        }
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_holds_its_destination_instead_of_the_playhead() {
    for change in ["inside", "outside", "playhead", "deleted", "unrelated lock"] {
        let f = Fixture::new(8);
        let track = f.track("V1").await;
        let (sequence, basis) = f.inspect().await;
        let clips = v1(&sequence);
        f.colleague(&[match change {
            "inside" => opacity(clips[4], 0.25),
            "deleted" => ("edit.delete", json!({"clips": [clips[4]]})),
            "playhead" => opacity(clips[0], 0.25),
            "unrelated lock" => ("timeline.setTrack", json!({"track": "V3", "locked": true})),
            _ => opacity(clips[6], 0.25),
        }]);
        let before = std::fs::read(f.file()).unwrap();
        let answer = f
            .call(
                "run",
                json!({"basis": basis, "steps": [{"command": "timeline.move", "params": {
                    "moves": [{"id": clip_id(clips[2]), "track": track, "start": 4}]
                }}]}),
            )
            .await;
        if matches!(change, "inside" | "deleted") {
            let error = answer.expect_err("overwritten destination changed");
            assert_eq!(error["error"]["code"], "conflict", "{error}");
            if change == "inside" {
                assert_conflict(&error, &clip_id(clips[4]), "changed");
            }
            assert_eq!(std::fs::read(f.file()).unwrap(), before);
        } else {
            answer.unwrap();
        }
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn moves_hold_the_transitions_they_remove() {
    for changed in [true, false] {
        let f = Fixture::new(8);
        let (sequence, _) = f.inspect().await;
        let clips = v1(&sequence);
        let track = f.track("V1").await;
        let made = f.colleague(&[("sequence.applyVideoTransition", json!({"clip": clips[2], "edge": "out", "duration": 4 * 10_594_584_000_i64}))]);
        let transition = made[0]["transition"].clone();
        let (_, basis) = f.inspect().await;
        f.colleague(&[if changed {
            ("sequence.setTransition", json!({"transition": transition, "reverse": true}))
        } else {
            opacity(clips[6], 0.25)
        }]);
        let answer = f
            .call(
                "run",
                json!({"basis": basis, "steps": [{"command": "timeline.move", "params": {
                    "moves": [{"id": clip_id(clips[2]), "track": track, "start": 4}]
                }}]}),
            )
            .await;
        if changed {
            assert_conflict(&answer.expect_err("removed transition changed"), &format!("transition:{transition}"), "changed");
        } else {
            answer.unwrap();
        }
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn insert_moves_hold_the_captions_they_ripple() {
    for changed in [true, false] {
        let f = Fixture::new(8);
        let (sequence, _) = f.inspect().await;
        let clips = v1(&sequence);
        let track = f.track("V1").await;
        let made = f.colleague(&[("caption.add", json!({"text": "Mine", "time": 1524096000000_i64}))]);
        let (_, basis) = f.inspect().await;
        f.colleague(&[if changed { ("caption.setText", json!({"caption": made[0]["caption"], "text": "Theirs"})) } else { opacity(clips[1], 0.25) }]);
        let answer = f
            .call(
                "run",
                json!({"basis": basis, "steps": [{"command": "timeline.move", "params": {
                    "moves": [{"id": clip_id(clips[2]), "track": track, "start": 4}], "insert": true
                }}]}),
            )
            .await;
        if changed {
            assert_conflict(&answer.expect_err("rippled caption changed"), &sequence_id(&sequence["id"]), "changed");
        } else {
            answer.unwrap();
        }
        f.shutdown().await;
    }
}

/// A snapped move (`snap`, `linked`) is the editor's form of `timeline.move`; its premise, the
/// sequence's markers, is asserted on the editor's path (wasm `closed_commands_editor_path.rs`
/// `a_snapped_move_rests_on_the_sequence_markers`).
#[tokio::test(flavor = "multi_thread")]
async fn a_snapped_move_is_refused_for_an_agent() {
    let f = Fixture::new(8);
    let (sequence, _) = f.inspect().await;
    f.colleague(&[("marker.add", json!({"time": 1028764800000_i64}))]);
    let (_, basis) = f.inspect().await;
    f.colleague(&[("marker.clearAll", json!({"target": "program"}))]);
    let before = std::fs::read(f.file()).unwrap();
    let error = f
        .refused(
            "run",
            json!({"basis": basis, "steps": [{"command": "timeline.move", "params": {
                "moves": [{"clip": v1(&sequence)[2], "track": "V1", "time": 4 * SECOND}], "linked": false, "snap": "markers"
            }}]}),
        )
        .await;
    assert_eq!(error["error"]["code"], "invalid-params", "{error}");
    assert!(error["error"]["message"].as_str().unwrap_or_default().contains("write it as timeline.move {"), "{error}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "a refused call leaves the file as it was");
    f.shutdown().await;
}

/// `mixer.setStrip` and `mixer.setSend` are the editor's; what they write by name, folded name,
/// ordinal, output and send target is asserted on the editor's path (wasm
/// `closed_commands_editor_path.rs` `mixer_strips_named_by_name_folded_name_or_ordinal_take_the_pan_and_keep_the_volume`,
/// `a_strips_output_and_a_sends_target_are_the_submix_named_by_id`).
#[tokio::test(flavor = "multi_thread")]
async fn mixer_strip_and_send_references_are_refused_for_an_agent() {
    for reference in ["name", "folded name", "ordinal", "output", "send target"] {
        for changed in [true, false] {
            let f = Fixture::new(2);
            let made = f.colleague(&[("mixer.addSubmix", json!({"name": "Dialogue"})), ("mixer.addSubmix", json!({"name": "Other"}))]);
            let submix = made[0]["id"].as_u64().unwrap();
            let (sequence, _) = f.inspect().await;
            let audio = sequence["audio"][0]["id"].as_u64().unwrap();
            if reference == "send target" {
                f.colleague(&[("mixer.addSend", json!({"strip": audio, "submix": "S2"}))]);
            }
            let (_, basis) = f.inspect().await;
            f.colleague(&[if changed { ("mixer.setStrip", json!({"strip": submix, "volume": -7})) } else { opacity(v1(&sequence)[0], 0.25) }]);
            let step = match reference {
                "name" => json!({"command": "mixer.setStrip", "params": {"strip": "Dialogue", "pan": 0.1}}),
                "folded name" => json!({"command": "mixer.setStrip", "params": {"strip": " dialogue ", "pan": 0.1}}),
                "ordinal" => json!({"command": "mixer.setStrip", "params": {"strip": "S1", "pan": 0.1}}),
                "output" => json!({"command": "mixer.setStrip", "params": {"strip": audio, "output": submix}}),
                _ => json!({"command": "mixer.setSend", "params": {"strip": audio, "send": 0, "target": submix}}),
            };
            let command = step["command"].as_str().unwrap().to_owned();
            refused_for_an_agent(&f, json!({"basis": basis, "steps": [step]}), &command).await;
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn numeric_model_limits_are_declared_and_enforced() {
    let f = Fixture::new(2);
    let (sequence, _) = f.inspect().await;
    let audio = format!("track:{}", sequence["audio"][0]["id"]);
    let described = f.ok("query", json!({"describe": "*"})).await;
    for (ty, field, min, max) in [("Track", "volume", -96, 15), ("Track", "pan", -1, 1), ("Sequence", "masterVolume", -96, 15)] {
        let schema = &described["describe"]["types"][ty]["fields"][field];
        assert_eq!((schema["minimum"].clone(), schema["maximum"].clone()), (json!(min), json!(max)), "{ty}.{field}: {schema}");
    }
    let track = f.track("A1").await;
    for (field, bad, good) in [("volume", json!(16), json!(-12)), ("pan", json!(-1.01), json!(0.4))] {
        let before = std::fs::read(f.file()).unwrap();
        f.refused("run", json!({"steps": [{"command": "timeline.setTrack", "params": {"ids": [track], field: bad}}]})).await;
        assert_eq!(std::fs::read(f.file()).unwrap(), before);
        f.ok("run", json!({"steps": [{"command": "timeline.setTrack", "params": {"ids": [track], field: good}}]})).await;
        let read = f.ok("query", json!({"objects": [audio]})).await;
        assert_eq!(read["objects"][0]["fields"][field], good);
    }
    f.refused("run", json!({"steps": [{"command": "clip.set", "params": {"ids": [clip_id(v1(&sequence)[0])], "speed": -1}}]})).await;
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::excessive_precision, reason = "Match the higher-precision batch input and assert its f32 storage rounding.")]
async fn batch_color_receipt_reports_stored_precision() {
    let f = Fixture::new(2);
    let (sequence, _) = f.inspect().await;
    let clip = v1(&sequence)[0];
    let applied = f.ok("run", json!({"steps": [{"command": "effect.apply", "params": {"id": clip_id(clip), "effect": {"kind": "tint"}}}]})).await;
    let place = applied["completed"][0]["result"]["effect"].clone();
    let (sequence, _) = f.inspect().await;
    let slot = sequence["video"][0]["items"][0]["effects"].as_array().unwrap().iter().position(|effect| effect["effect"] == "tint").unwrap();
    let ran = f
        .ok(
            "run",
            json!({"changes": "all", "steps": [{"command": "effect.setParam", "params": {"id": clip_id(clip), "effect": place,
        "param": "black", "value": {"rgbFloat": [0.123456789, 0.2, 0.3]}}}]}),
        )
        .await;
    let edits = entry(&ran["changes"]["changed"], &clip_id(clip))["edits"].as_array().unwrap();
    // The receipt tells the parameter's value at `black.value` or at a leaf inside it: the
    // colour's first channel, read at the path that is left.
    // (A kdm.Color is an object: setting `rgbFloat` also tells the `rgb` it replaced, as null.)
    let told = format!("effects.{slot}.params.black.value");
    let channel = format!("{told}.value.rgbFloat");
    let edit = edits
        .iter()
        .find(|edit| {
            edit["field"].as_str().is_some_and(|field| {
                field.starts_with(&told)
                    && (field == channel || channel.starts_with(&format!("{field}.")) || field.starts_with(&format!("{channel}.")))
            })
        })
        .unwrap_or_else(|| panic!("{ran}"));
    let inside: Vec<&str> = ["value", "rgbFloat", "0"]
        .into_iter()
        .skip(edit["field"].as_str().unwrap()[told.len()..].split('.').filter(|part| !part.is_empty()).count())
        .collect();
    let after = inside.iter().fold(&edit["after"], |at, key| key.parse::<usize>().map_or(&at[*key], |index| &at[index]));
    let disk = kdm_model::file::decode(&std::fs::read(f.file()).unwrap()).unwrap();
    let clip = &disk.project.sequence(kition_film_project::ItemId(sequence["id"].as_u64().unwrap())).unwrap().video_tracks[0].items[0];
    // A kdm.Color channel is written as the shortest decimal of its f32 (0.12345679), not the
    // f32 widened to f64.
    let shortest = |channel: f32| json!(channel.to_string().parse::<f64>().unwrap());
    let stored = shortest(clip.effects.iter().find(|effect| effect.effect == "tint").unwrap().params["black"].value.as_color().unwrap()[0]);
    assert_eq!(*after, stored, "{ran}");
    assert_eq!(*after, shortest(0.123456789_f32));
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mixer_strip_by_ordinal_is_refused_for_an_agent() {
    let f = Fixture::new(2);
    let made = f.colleague(&[("mixer.addSubmix", json!({"name": "First"})), ("mixer.addSubmix", json!({"name": "Second"}))]);
    let (_, basis) = f.inspect().await;
    f.colleague(&[("mixer.deleteSubmix", json!({"strip": made[0]["id"]}))]);
    refused_for_an_agent(
        &f,
        json!({"basis": basis, "steps": [{"command": "mixer.setStrip", "params": {"strip": "S1", "pan": 0.1}}]}),
        "mixer.setStrip",
    )
    .await;
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn editing_a_search_bin_is_refused_for_an_agent() {
    for changed in [true, false] {
        let f = Fixture::new(2);
        let made = f.colleague(&[("bin.addSearch", json!({"text": "Color", "name": "Mine"})), ("bin.addSearch", json!({"text": "Other"}))]);
        let bin = made[0]["bin"].as_u64().unwrap();
        let (_, basis) = f.inspect().await;
        f.colleague(&[("project.editSearchBin", json!({"bin": made[usize::from(!changed)]["bin"], "name": "Theirs"}))]);
        refused_for_an_agent(
            &f,
            json!({"basis": basis, "steps": [{"command": "project.editSearchBin", "params": {"bin": bin, "name": "New name"}}]}),
            "project.editSearchBin",
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn batch_effect_numbers_obey_the_engines_hard_limits() {
    let f = Fixture::new(2);
    let (sequence, _) = f.inspect().await;
    let clip = v1(&sequence)[0];
    let before = std::fs::read(f.file()).unwrap();
    f.refused("batch", json!({"ops": [{"op": "set", "target": clip, "field": "effects.1.params.opacity.value.value", "value": 1.01}]})).await;
    assert_eq!(std::fs::read(f.file()).unwrap(), before);
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn caption_text_survives_an_unrelated_whole_list_edit() {
    for changed in [true, false] {
        let f = Fixture::new(2);
        let made = f.colleague(&[
            ("caption.add", json!({"text": "Mine", "time": 254016000000_i64})),
            ("caption.add", json!({"text": "Other", "time": 1270080000000_i64})),
        ]);
        let caption = made[0]["caption"].as_u64().unwrap();
        let (sequence, basis) = f.inspect().await;
        rewrite(&f.file(), |project| {
            let seq = project.sequence_mut(kition_film_project::ItemId(sequence["id"].as_u64().unwrap())).unwrap();
            seq.caption_tracks[0].captions[usize::from(!changed)].text = "Theirs".to_owned();
        });
        let answer = f
            .call(
                "run",
                json!({"basis": basis, "steps": [{"command": "caption.set", "params": {"id": format!("caption:{caption}"), "text": "New text"}}]}),
            )
            .await;
        if changed {
            assert_conflict(&answer.expect_err("target caption changed"), &sequence_id(sequence["id"].as_u64().unwrap()), "changed");
        } else {
            answer.unwrap();
        }
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn caption_text_follows_its_track_after_deleting_an_earlier_track() {
    let f = Fixture::new(2);
    let made = f.colleague(&[("caption.newTrack", json!({"name": "First"})), ("caption.newTrack", json!({"name": "Second"}))]);
    let caption = f.colleague(&[("caption.add", json!({"track": made[1]["track"], "time": 254016000000_i64, "text": "Mine"}))])[0]["caption"].clone();
    let (_, basis) = f.inspect().await;
    f.colleague(&[("caption.deleteTrack", json!({"track": made[0]["track"]}))]);
    f.ok("run", json!({"basis": basis, "steps": [{"command": "caption.set", "params": {"id": format!("caption:{caption}"), "text": "New text"}}]}))
        .await;
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sdk_replacement_diagnostic_reproduction() {
    let f = Fixture::new(12);
    let track = f.track("V1").await;
    let (sequence, basis) = f.inspect().await;
    let item = sequence["video"][0]["items"][0]["item"].clone();
    f.colleague(&[("timeline.place", json!({"item": item, "track": "V1", "time": 2540160000000_i64}))]);
    // The agent's placement of the item over 10 s, overwriting what is there.
    let answer = f
        .refused(
            "run",
            json!({"basis": basis, "steps": [{"command": "timeline.place", "params": {"item": item_id(&item), "track": track, "start": 10}}]}),
        )
        .await;
    // A replacement has its own identity. It is never an in-place clipId edit.
    let removed = v1(&sequence)[10];
    assert!(ids(&answer["others"]["deleted"]).contains(&clip_id(removed)), "{answer}");
    assert!(!ids(&answer["others"]["created"]).is_empty(), "{answer}");
    assert!(
        !answer["others"]["changed"].as_array().unwrap().iter().any(|change| change["edits"]
            .as_array()
            .unwrap()
            .iter()
            .any(|edit| edit["field"] == "clipId" && edit["before"] != edit["after"])),
        "{answer}"
    );
    assert_eq!(answer["error"]["code"], "conflict", "{answer}");
    assert!(answer["conflicts"].as_array().unwrap().iter().any(|conflict| conflict["reason"] == "relocated"), "{answer}");
    println!("SDK replacement diagnostic reproduction: {answer}");
    f.shutdown().await;
}
