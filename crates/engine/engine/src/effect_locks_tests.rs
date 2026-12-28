use serde_json::{Value, json};

use crate::Session;
use kition_film_project::ClipId;
use kition_media_time::Tick;

/// The demo film with a shot of V1 and its sound on A1 that have something for each command to change:
/// a graded shot with a blur, a keyframe on its scale and a mask, a typed sound, and another shot with
/// an effect of its own on the clipboard. Answers the shot, its sound and the keyframe's media time.
fn film() -> (Session, u64, u64, i64) {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    let q = s.active_sequence().unwrap();
    let shot = q.video_tracks[0].items[3].clone();
    let (other, sound) = (q.video_tracks[0].items[1].id.0, q.audio_tracks[0].items[3].id.0);
    assert_eq!((shot.link.is_some(), shot.link), (true, q.audio_tracks[0].items[3].link), "the shot and its sound are linked");
    let at = shot.start + Tick(shot.duration.0 / 2);
    s.set_playhead(at);
    let clip = shot.id.0;
    for (command, params) in [
        ("effect.apply", json!({"clips": [other], "effect": "invert"})),
        ("timeline.select", json!({"clips": [other]})),
        ("edit.copy", json!({})),
        ("effect.apply", json!({"clips": [clip], "effect": "gaussianBlur"})),
        ("effect.setParam", json!({"clip": clip, "effect": "motion", "param": "scale", "value": 0.5, "time": at.0})),
        ("mask.add", json!({"clip": clip, "effect": "opacity", "shape": "ellipse", "center": [960, 540], "size": [600, 600]})),
        ("audioMixing.setType", json!({"clips": [sound], "kind": "dialogue"})),
        ("timeline.select", json!({"clips": [clip]})),
    ] {
        s.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    (s, clip, sound, shot.source_time_at(at).0)
}

fn lock(s: &mut Session, track: &str, locked: bool) {
    s.execute("timeline.setTrack", json!({"track": track, "locked": locked})).unwrap();
}

/// Runs `command`, which the lock of a track refuses: the film and its history stay as they are.
fn refused(s: &mut Session, command: &str, params: &Value) {
    let (kept, undo) = (kdm_model::file::encode(&s.project), s.history.undo.len());
    let error = s.execute(command, params.clone()).expect_err(command).to_string();
    assert_eq!(error, "edit failed: track is locked", "{command}");
    assert!(kdm_model::file::encode(&s.project) == kept, "{command}: a refused command changed the film");
    assert_eq!(s.history.undo.len(), undo, "{command}");
}

#[test]
fn deleting_tracks_respects_locks() {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"name": "Cut", "video": 2, "audio": 2})).unwrap();
    let item = s.execute("item.newBarsAndTone", json!({"duration": 254_016_000_000_i64})).unwrap();
    s.execute("timeline.place", json!({"item": item["item"], "track": "V1", "audioTrack": "A1", "time": 0})).unwrap();
    let video = s.active_sequence().unwrap().video_tracks[0].id;
    assert_eq!(s.active_sequence().unwrap().video_tracks[0].items.len(), 1);
    lock(&mut s, "V1", true);
    refused(&mut s, "sequence.deleteTrack", &json!({"track": "v1"}));
    refused(&mut s, "sequence.deleteTrack", &json!({"track": video.0}));
    refused(&mut s, "sequence.deleteTracks", &json!({"video": "V1", "audio": "A1"}));
    lock(&mut s, "V1", false);
    // An empty locked track has nothing to keep.
    lock(&mut s, "A2", true);
    s.execute("sequence.deleteTracks", json!({"audio": "empty"})).unwrap();
    assert_eq!(s.active_sequence().unwrap().audio_tracks.len(), 1);
    s.execute("sequence.deleteTrack", json!({"track": "V1"})).unwrap();
    assert!(s.active_sequence().unwrap().track(video).is_none());
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.active_sequence().unwrap().track(video).unwrap().items.len(), 1);
}

/// Every command that writes the effects of a clip, their keyframes or their masks, is refused while the
/// clip's track is locked, and does its work again once that is unlocked.
#[test]
fn a_locked_track_keeps_the_effects_of_its_clips() {
    let (_, clip, sound, key) = film();
    let input_lut = format!("builtin:{}", kition_film_render::luts::input_builtins().next().unwrap().id);
    let preset = crate::presets::builtin_presets().into_iter().find(|preset| !crate::presets::is_audio(preset)).unwrap().name;
    let mask = |more: Value| {
        let mut params = json!({"clip": clip, "effect": "opacity", "mask": 0});
        params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        params
    };
    let scale = |more: Value| {
        let mut params = json!({"clip": clip, "effect": "motion", "param": "scale", "mediaTime": key});
        params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        params
    };
    let commands = [
        ("effect.apply", json!({"clips": [clip], "effect": "invert"})),
        ("effect.remove", json!({"clip": clip, "index": 0})),
        ("effect.move", json!({"clip": clip, "index": 0, "to": 1})),
        ("effect.setParam", json!({"clip": clip, "effect": "opacity", "param": "opacity", "value": 0.5})),
        ("effect.toggleAnimation", json!({"clip": clip, "effect": "motion", "param": "rotation"})),
        ("effect.toggleEnabled", json!({"clip": clip, "index": 0})),
        ("effect.reset", json!({"clip": clip, "index": 0})),
        ("effect.addKeyframe", json!({"clip": clip, "effect": "opacity", "param": "opacity"})),
        ("effect.deleteKeyframe", scale(json!({}))),
        ("effect.moveKeyframe", scale(json!({"to": key + 1}))),
        ("effect.setInterpolation", scale(json!({"interpolation": "hold"}))),
        ("effect.setKeyframe", scale(json!({"value": 0.25}))),
        ("edit.pasteAttributes", json!({"clips": [clip]})),
        ("edit.removeAttributes", json!({"clips": [clip]})),
        ("preset.apply", json!({"clips": [clip], "preset": preset})),
        ("clip.fitToFrame", json!({"clips": [clip]})),
        ("clip.fillFrame", json!({"clips": [clip]})),
        ("color.applyPreset", json!({"clips": [clip], "name": "Neutral Mono"})),
        ("color.setInputLut", json!({"clip": clip, "lut": input_lut})),
        ("color.setLook", json!({"clip": clip, "lut": "builtin:look-monochrome"})),
        ("color.setSection", json!({"clip": clip, "section": "basic", "on": false})),
        ("color.applyMatch", json!({"clip": clip, "referenceTime": 0})),
        ("mask.add", json!({"clip": clip, "effect": "opacity"})),
        ("mask.remove", mask(json!({}))),
        ("mask.set", mask(json!({"inverted": true}))),
        ("mask.moveVertex", mask(json!({"vertex": 0, "delta": [10, 0]}))),
        ("mask.translate", mask(json!({"delta": [10, 0]}))),
        ("mask.addVertex", mask(json!({"after": 0, "at": [500, 500]}))),
        ("mask.removeVertex", mask(json!({"vertex": 0}))),
        ("mask.toggleVertexSmooth", mask(json!({"vertex": 0}))),
        ("graphics.nudgeLeft", json!({})),
        ("audioMixing.setType", json!({"clips": [sound], "kind": "sfx"})),
        ("audioMixing.clearType", json!({"clips": [sound]})),
        ("audioMixing.set", json!({"clips": [sound], "key": "repair.noise.on", "value": true})),
        ("audioMixing.applyPreset", json!({"clips": [sound], "preset": "Podcast Voice"})),
        ("clip.volumeUp", json!({})),
        ("clipMixer.set", json!({"clip": sound, "value": -3.0})),
    ];
    for (command, params) in commands {
        let (mut s, ..) = film();
        for track in ["V1", "A1"] {
            lock(&mut s, track, true);
        }
        refused(&mut s, command, &params);
        for track in ["V1", "A1"] {
            lock(&mut s, track, false);
        }
        let open = kdm_model::file::encode(&s.project);
        s.execute(command, params).unwrap_or_else(|error| panic!("{command} on an open track: {error}"));
        assert!(kdm_model::file::encode(&s.project) != open, "{command} changed nothing on an open track");
    }
    // tracking writes its keyframes later: it does not start on a locked track
    let (mut s, ..) = film();
    lock(&mut s, "V1", true);
    refused(&mut s, "mask.track", &mask(json!({})));
    assert!(s.jobs.is_empty() && s.mask_jobs.is_empty());
}

/// Only the tracks of the clips a command changes count: a linked sound it leaves alone, or a clip it
/// passes over, may be on a locked one.
#[test]
fn a_lock_stops_only_the_effect_commands_that_change_its_clips() {
    let (mut s, clip, sound, _) = film();
    let effects = |s: &Session, clip: u64| s.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().1.effects.clone();
    lock(&mut s, "A1", true);
    let kept = effects(&s, sound);
    let picture = json!({"clips": [clip], "volume": false, "channelVolume": false, "panner": false});
    for (command, params) in [
        // a video effect passes over the sound named with it
        ("effect.apply", json!({"clips": [clip, sound], "effect": "invert"})),
        // the attributes chosen are the picture's
        ("edit.pasteAttributes", picture.clone()),
        ("edit.removeAttributes", picture),
        ("graphics.nudgeLeft", json!({})),
    ] {
        let before = effects(&s, clip);
        s.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"));
        assert_ne!(effects(&s, clip), before, "{command}");
    }
    assert_eq!(effects(&s, sound), kept);
    // with every attribute chosen, the linked sound on A1 would change too
    for command in ["edit.pasteAttributes", "edit.removeAttributes"] {
        refused(&mut s, command, &json!({"clips": [clip]}));
    }
}
