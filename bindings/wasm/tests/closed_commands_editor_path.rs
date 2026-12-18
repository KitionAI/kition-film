//! The editor's own path of commands an agent no longer runs (`kit.json` `agent.editorOnly`, and
//! the members of `timeline.move` an agent does not send): what each write rests on, and what
//! the document holds after the person runs it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_film_engine::project::{ClipId, ItemId, Project};
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::json;

const FILE: &str = "Edit.kfilm";
/// Ticks in a second.
const SECOND: i64 = 254_016_000_000;

/// A 320 x 180 project whose sequence holds `clips` one-second colour mattes end to end on V1
/// (clip `n` from `n` s), each of its own matte item.
fn project(clips: usize) -> FilmDocument {
    let mut doc = FilmDocument::create(FILE, 320, 180).unwrap();
    for n in 0..clips {
        let color = format!("#{:02x}{:02x}{:02x}", (n * 37) % 256, (n * 91) % 256, (n * 53) % 256);
        let matte = doc.execute("item.newColorMatte", json!({ "color": {"rgb": color}, "duration": 254016000000_i64 })).unwrap();
        doc.execute("timeline.place", json!({ "item": matte["item"], "track": "V1", "time": n as i64 * 254_016_000_000 })).unwrap();
    }
    doc
}

/// The clip ids on V1, in order.
fn v1(doc: &FilmDocument) -> Vec<u64> {
    doc.inspect().unwrap()["sequence"]["video"][0]["items"].as_array().unwrap().iter().map(|clip| clip["clip"].as_u64().unwrap()).collect()
}

fn sequence_id(doc: &FilmDocument) -> u64 {
    doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap()
}

/// The project as the saved file holds it.
fn saved(doc: &FilmDocument) -> Project {
    kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project
}

/// Every clip id on every video track of the open sequence.
fn video_clips(doc: &FilmDocument) -> Vec<u64> {
    doc.inspect().unwrap()["sequence"]["video"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|track| track["items"].as_array().unwrap().iter().map(|clip| clip["clip"].as_u64().unwrap()).collect::<Vec<_>>())
        .collect()
}

#[test]
fn a_snapped_move_rests_on_the_sequence_markers() {
    let mut doc = project(8);
    let sequence = sequence_id(&doc);
    doc.execute("marker.add", json!({"time": 1028764800000_i64})).unwrap();
    let clip = v1(&doc)[2];
    let under = doc
        .under("timeline.move", &json!({"moves": [{"clip": clip, "track": "V1", "time": 4 * SECOND}], "linked": false, "snap": "markers"}))
        .unwrap()
        .unwrap();
    assert!(
        under
            .premises
            .iter()
            .any(|need| need.id == json!(sequence)
                && need.fields.as_ref().is_some_and(|fields| fields.iter().any(|field| field == "sequence.markers"))),
        "{under:?}"
    );
}

#[test]
fn mixer_strips_named_by_name_folded_name_or_ordinal_take_the_pan_and_keep_the_volume() {
    for strip in ["Dialogue", " dialogue ", "S1"] {
        let mut doc = project(2);
        let submix = doc.execute("mixer.addSubmix", json!({"name": "Dialogue"})).unwrap()["id"].as_u64().unwrap();
        doc.execute("mixer.addSubmix", json!({"name": "Other"})).unwrap();
        doc.execute("mixer.setStrip", json!({"strip": submix, "volume": -7})).unwrap();
        let written = doc.execute("mixer.setStrip", json!({"strip": strip, "pan": 0.1})).unwrap();
        assert_eq!(written["id"], submix, "{strip}: {written}");
        let project = saved(&doc);
        let bus = project.sequence(ItemId(sequence_id(&doc))).unwrap().submix_tracks.iter().find(|track| track.id.0 == submix).unwrap();
        assert_eq!((bus.pan, bus.volume), (0.1, -7.0), "{strip}");
    }
}

#[test]
fn a_strips_output_and_a_sends_target_are_the_submix_named_by_id() {
    for reference in ["output", "send target"] {
        let mut doc = project(2);
        let submix = doc.execute("mixer.addSubmix", json!({"name": "Dialogue"})).unwrap()["id"].as_u64().unwrap();
        doc.execute("mixer.addSubmix", json!({"name": "Other"})).unwrap();
        let audio = doc.inspect().unwrap()["sequence"]["audio"][0]["id"].as_u64().unwrap();
        if reference == "output" {
            doc.execute("mixer.setStrip", json!({"strip": audio, "output": submix})).unwrap();
        } else {
            doc.execute("mixer.addSend", json!({"strip": audio, "submix": "S2"})).unwrap();
            doc.execute("mixer.setSend", json!({"strip": audio, "send": 0, "target": submix})).unwrap();
        }
        let project = saved(&doc);
        let track = project.sequence(ItemId(sequence_id(&doc))).unwrap().audio_tracks.iter().find(|track| track.id.0 == audio).unwrap();
        let routed = if reference == "output" { track.mixer.output.map(|id| id.0) } else { Some(track.mixer.sends[0].target.0) };
        assert_eq!(routed, Some(submix), "{reference}");
    }
}

#[test]
fn submix_routing_stores_the_output_and_send_target_and_keeps_the_strips_name() {
    for command in ["mixer.setStrip", "mixer.addSend", "mixer.setSend"] {
        let mut doc = project(1);
        let sequence = sequence_id(&doc);
        let mut strips = Vec::new();
        for n in 0..5 {
            strips.push(doc.execute("mixer.addSubmix", json!({"name": format!("Bus {n}")})).unwrap()["id"].as_u64().unwrap());
        }
        let (source, target) = (strips[0], strips[2]);
        if command == "mixer.setSend" {
            doc.execute("mixer.addSend", json!({"strip": source, "submix": strips[4]})).unwrap();
        }
        doc.execute("mixer.setStrip", json!({"strip": source, "name": "Colleague"})).unwrap();
        let params = match command {
            "mixer.setStrip" => json!({"strip": source, "output": target}),
            "mixer.addSend" => json!({"strip": source, "submix": target}),
            _ => json!({"strip": source, "send": 0, "target": target}),
        };
        doc.execute(command, params).unwrap();
        let project = saved(&doc);
        let strip = project.sequence(ItemId(sequence)).unwrap().submix_tracks.iter().find(|strip| strip.id.0 == source).unwrap();
        assert_eq!(strip.name, "Colleague", "{command}");
        if command == "mixer.setStrip" {
            assert_eq!(strip.mixer.output.map(|id| id.0), Some(target));
        } else {
            assert_eq!(strip.mixer.sends.last().unwrap().target.0, target, "{command}");
        }
    }
}

#[test]
fn caption_track_commands_write_only_the_named_track() {
    for command in ["caption.setTrack", "caption.deleteTrack", "caption.setStyle"] {
        let mut doc = project(3);
        doc.execute("caption.newTrack", json!({"name": "Mine"})).unwrap();
        doc.execute("caption.newTrack", json!({"name": "Other"})).unwrap();
        let track = doc.execute("caption.list", json!({})).unwrap()["tracks"][0]["id"].as_u64().unwrap();
        doc.execute("caption.setTrack", json!({"track": "C2", "name": "Theirs"})).unwrap();
        let params = match command {
            "caption.setTrack" => json!({"track": track, "name": "Mine again"}),
            "caption.setStyle" => json!({"track": track, "fontSize": 40}),
            _ => json!({"track": track}),
        };
        doc.execute(command, params).unwrap();
        let mut reopened = FilmDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
        let listed = reopened.execute("caption.list", json!({})).unwrap();
        let mine = listed["tracks"].as_array().unwrap().iter().find(|found| found["id"] == track);
        match command {
            "caption.setTrack" => assert_eq!(mine.unwrap()["name"], "Mine again"),
            "caption.setStyle" => assert_eq!(mine.unwrap()["style"]["fontSize"], 40.0),
            _ => assert!(mine.is_none()),
        }
        assert!(listed["tracks"].as_array().unwrap().iter().any(|found| found["name"] == "Theirs"), "{command}: {listed}");
    }
}

#[test]
fn automation_keeps_clips_outside_the_track_and_interval_it_writes() {
    for case in ["other track", "after overlap", "between markers"] {
        let mut doc = project(24);
        let clear = doc.inspect().unwrap()["sequence"]["video"][0]["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|clip| (10 * SECOND..22 * SECOND).contains(&clip["start"].as_i64().unwrap()))
            .map(|clip| clip["clip"].clone())
            .collect::<Vec<_>>();
        doc.execute("edit.delete", json!({"clips": clear})).unwrap();
        if case == "between markers" {
            doc.execute("marker.add", json!({"time": 2540160000000_i64})).unwrap();
            doc.execute("marker.add", json!({"time": 5080320000000_i64})).unwrap();
        }
        let item = doc.inspect().unwrap()["sequence"]["video"][0]["items"][1]["item"].as_u64().unwrap();
        let track = if case == "other track" { "V2" } else { "V1" };
        let seconds = match case {
            "after overlap" => 11.6,
            "between markers" => 15.0,
            _ => 10.0,
        };
        let placed = doc
            .execute("timeline.place", json!({"item": item, "track": track, "time": kition_film_engine::time::Tick::from_seconds_f64(seconds).0}))
            .unwrap();
        let theirs = placed["clips"][0].as_u64().unwrap();
        let mut params = json!({"items": [item, item], "method": "overwrite", "videoTransition": false, "audioTransition": false});
        if case == "between markers" {
            params["placement"] = json!("unnumberedMarkers");
        }
        doc.execute("playhead.set", json!({"time": 2540160000000_i64})).unwrap();
        doc.execute("clip.automateToSequence", params).unwrap_or_else(|error| panic!("{case}: {error}"));
        let reopened = FilmDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
        assert!(video_clips(&reopened).contains(&theirs), "{case}: clip {theirs} lost: {}", reopened.inspect().unwrap());
    }
}

#[test]
fn an_insert_at_markers_leaves_a_caption_track_without_sync_lock_unchanged() {
    let mut doc = project(2);
    let track = doc.execute("caption.newTrack", json!({"name": "Captions"})).unwrap()["track"].as_u64().unwrap();
    doc.execute("marker.add", json!({"time": 2540160000000_i64})).unwrap();
    doc.execute("caption.setTrack", json!({"track": track, "syncLock": false})).unwrap();
    let item = doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["item"].as_u64().unwrap();
    doc.execute("caption.add", json!({"track": track, "time": 3810240000000_i64, "duration": 254016000000_i64, "text": "Theirs"})).unwrap();
    let before = doc.execute("caption.list", json!({})).unwrap();
    doc.execute("clip.automateToSequence", json!({"items": [item], "method": "insert", "placement": "unnumberedMarkers"})).unwrap();
    let mut reopened = FilmDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
    let after = reopened.execute("caption.list", json!({})).unwrap();
    assert_eq!(after["tracks"][0]["captions"], before["tracks"][0]["captions"]);
}

#[test]
fn grouping_a_clip_sets_its_group_and_ungrouping_clears_it() {
    let mut doc = project(1);
    let sequence = sequence_id(&doc);
    doc.execute("sequence.new", json!({"name": "Other"})).unwrap();
    doc.execute("sequence.open", json!({"id": sequence})).unwrap();
    let clip = v1(&doc)[0];
    let group = |doc: &FilmDocument| saved(doc).sequence(ItemId(sequence)).unwrap().find_item(ClipId(clip)).unwrap().1.group;
    doc.execute("timeline.select", json!({"clips": [clip]})).unwrap();
    doc.execute("clip.ungroup", json!({})).unwrap();
    assert!(group(&doc).is_none(), "an ungrouped clip stays ungrouped");
    doc.execute("clip.group", json!({})).unwrap();
    assert!(group(&doc).is_some(), "clip.group sets the clip's group");
    doc.execute("clip.ungroup", json!({})).unwrap();
    assert!(group(&doc).is_none(), "clip.ungroup clears it");
}

#[test]
fn a_graphics_reset_duration_stops_at_the_next_clip_on_its_track() {
    for change in ["next-name", "later-append"] {
        let mut doc = FilmDocument::create(FILE, 320, 180).unwrap();
        let graphic = doc.execute("graphics.newText", json!({"text":"Title","newClip":true,"track":0,"time":0,"duration":254016000000_i64})).unwrap()
            ["clip"]
            .as_u64()
            .unwrap();
        let item = doc.execute("item.newColorMatte", json!({"duration":254016000000_i64})).unwrap()["item"].as_u64().unwrap();
        let next = doc.execute("timeline.place", json!({"item":item,"track":"V1","time":2540160000000_i64})).unwrap()["clips"][0].as_u64().unwrap();
        if change == "next-name" {
            doc.execute("clip.rename", json!({"clip":next,"name":"Unrelated"})).unwrap();
        } else {
            doc.execute("timeline.place", json!({"item":item,"track":"V1","time":7620480000000_i64})).unwrap();
        }
        let sequence = sequence_id(&doc);
        doc.execute("graphics.resetDuration", json!({"clip":graphic,"duration":5080320000000_i64})).unwrap();
        let project = saved(&doc);
        assert_eq!(project.sequence(ItemId(sequence)).unwrap().find_item(ClipId(graphic)).unwrap().1.duration.0, 10 * SECOND, "{change}");
    }
}

/// The saved file of a two-clip project after another program renamed the first clip.
fn renamed_project() -> Vec<u8> {
    let mut doc = project(2);
    let clip = v1(&doc)[0];
    doc.execute("clip.rename", json!({"clip": clip, "name": "Outside"})).unwrap();
    doc.save(None).unwrap()
}

#[test]
fn local_editor_settings_leave_the_saved_file_unchanged() {
    for (command, params) in [
        ("sequence.snap", json!({"on":false})),
        ("sequence.linkedSelection", json!({"on":false})),
        ("sequence.nestSequences", json!({"on":false})),
        ("sequence.showThroughEdits", json!({"on":true})),
        ("marker.filterColors", json!({"hidden":["rose"]})),
        ("marker.rippleSequenceMarkers", json!({"on":true})),
        ("marker.copyPasteIncludesSequenceMarkers", json!({"on":true})),
        ("multicam.audioFollowsVideo", json!({"enabled":true})),
        ("multicam.selectionTopDown", json!({"enabled":true})),
        ("multicam.showPreviewMonitor", json!({"enabled":true})),
        ("multicam.autoAdjustQuality", json!({"enabled":true})),
        ("multicam.transmitView", json!({"enabled":true})),
        ("project.columns.resize", json!({"column":"name","width":125})),
        ("project.freeform.options", json!({"grid":25})),
        ("project.viewPreset.saveAs", json!({"slot":2,"name":"Working"})),
    ] {
        let file = renamed_project();
        let mut doc = FilmDocument::open(FILE, &file).unwrap();
        doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"));
        assert_eq!(doc.save(None).unwrap(), file, "{command} changes no project content");
    }
}

#[test]
fn targeting_toggles_leave_the_saved_file_unchanged() {
    for command in [
        "timeline.toggleAllVideoTargets",
        "timeline.toggleAllAudioTargets",
        "timeline.toggleAllSourceVideo",
        "timeline.toggleAllSourceAudio",
        "timeline.toggleTargetV2",
        "timeline.toggleTargetA2",
    ] {
        let mut doc = project(2);
        let track = if command.contains("Audio") || command.contains("A2") { "A2" } else { "V2" };
        doc.execute("timeline.setTrack", json!({"track": track, "muted": true})).unwrap();
        let file = doc.save(None).unwrap();
        let mut doc = FilmDocument::open(FILE, &file).unwrap();
        doc.execute(command, json!({})).unwrap_or_else(|error| panic!("{command}: {error}"));
        assert_eq!(doc.save(None).unwrap(), file, "{command}: editor targeting never changes project content");
    }
}

#[test]
fn a_sequential_overwrite_at_ten_seconds_leaves_the_clip_at_thirty_seconds() {
    let mut doc = project(8);
    let items = doc.inspect().unwrap()["sequence"]["video"][0]["items"].clone();
    let item = items[1]["item"].as_u64().unwrap();
    let placed = doc.execute("timeline.place", json!({"item": items[2]["item"], "track": "V1", "time": 7620480000000_i64})).unwrap();
    let theirs = placed["clips"][0].as_u64().unwrap();
    doc.execute("playhead.set", json!({"time": 2540160000000_i64})).unwrap();
    doc.execute("clip.automateToSequence", json!({"items": [item], "method": "overwrite"})).unwrap();
    let reopened = FilmDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
    let kept = reopened.inspect().unwrap()["sequence"]["video"][0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|clip| clip["clip"] == theirs)
        .map(|clip| clip["start"].as_i64().unwrap());
    assert_eq!(kept, Some(30 * SECOND), "the clip at 30 s is kept where it was");
}

#[test]
fn a_keyframe_edit_by_media_time_after_a_move_sets_the_key_it_names() {
    let mut doc = project(8);
    let sequence = sequence_id(&doc);
    let mine = v1(&doc)[2];
    doc.execute("effect.setParam", json!({"clip": mine, "effect": "opacity", "param": "opacity", "value": 0.8, "time": 635040000000_i64})).unwrap();
    let opacity = |doc: &FilmDocument| {
        let clip = saved(doc).sequence(ItemId(sequence)).unwrap().find_item(ClipId(mine)).unwrap().1.clone();
        clip.effects.iter().find(|effect| effect.effect == "opacity").unwrap().params["opacity"].clone()
    };
    let key = opacity(&doc).keyframes[0].time.0;
    let first = doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["item"].clone();
    doc.execute("timeline.place", json!({"item": first, "track": "V1", "time": 0, "insert": true})).unwrap();
    doc.execute("effect.setKeyframe", json!({"clip": mine, "effect": "opacity", "param": "opacity", "mediaTime": key, "value": 0.4})).unwrap();
    assert_eq!(opacity(&doc).keyframes[0].time.0, key, "the key at that source time");
    let reopened = FilmDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
    let seen = reopened.inspect().unwrap();
    let clip = seen["sequence"]["video"][0]["items"].as_array().unwrap().iter().find(|clip| clip["clip"] == mine).unwrap().clone();
    let param = clip["effects"].as_array().unwrap().iter().find(|effect| effect["effect"] == "opacity").unwrap()["params"]["opacity"].clone();
    assert_eq!(param["keyframes"][0]["value"], json!(0.4), "{param}");
}

#[test]
fn an_expanded_nest_placement_rests_on_the_clips_it_copies() {
    for expand in [true, false] {
        let mut doc = project(3);
        let outer = doc.inspect().unwrap()["sequence"]["id"].clone();
        let clips = v1(&doc);
        doc.execute("timeline.select", json!({"clips": [clips[1]]})).unwrap();
        let inner = doc.execute("clip.nest", json!({"name": "Inner"})).unwrap()["sequence"].clone();
        doc.execute("sequence.open", json!({"id": inner})).unwrap();
        let inside = v1(&doc)[0];
        doc.execute("sequence.open", json!({"id": outer})).unwrap();
        doc.execute("sequence.nestSequences", json!({"on": !expand})).unwrap();
        let under = doc.under("timeline.place", &json!({"item": inner, "track": "V2", "time": 6 * SECOND})).unwrap().unwrap();
        // The copy is of the nested sequence's content (its clip `inside` among it): the inner
        // sequence item with its whole `sequence` field; a nested clip only refers to it.
        let holds_content = under
            .premises
            .iter()
            .any(|need| need.id == inner && need.fields.as_ref().is_some_and(|fields| fields.iter().any(|field| field == "sequence")));
        assert_eq!(holds_content, expand, "expand={expand}, inside={inside}: {under:?}");
    }
}
