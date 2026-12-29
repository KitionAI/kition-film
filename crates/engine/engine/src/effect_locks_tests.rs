use serde_json::{Value, json};

use crate::Session;
use kition_film_project::ClipId;
use kition_film_render::remix::Remix;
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

/// Runs each command on a film `start` makes, refused while the track of its clip is locked, and doing its
/// work again once that is unlocked.
fn locked_then_open(start: impl Fn() -> (Session, Vec<u64>), commands: Vec<(&str, Value)>) {
    let set = |s: &mut Session, tracks: &[u64], locked: bool| {
        for track in tracks {
            s.execute("timeline.setTrack", json!({"track": track, "locked": locked})).unwrap();
        }
    };
    for (command, params) in commands {
        let (mut s, tracks) = start();
        set(&mut s, &tracks, true);
        refused(&mut s, command, &params);
        set(&mut s, &tracks, false);
        let open = s.project.clone();
        s.execute(command, params).unwrap_or_else(|error| panic!("{command} on an open track: {error}"));
        assert!(*s.project != *open, "{command} changed nothing on an open track");
    }
}

/// The clips of a locked track keep their gain, channels, speed, length, frame, name, label, links and the
/// rest. One of a linked pair is changed with the other, so a lock over either keeps both.
#[test]
fn a_locked_track_keeps_its_clips_as_they_are() {
    let (s, clip, sound, _) = film();
    let q = s.active_sequence().unwrap();
    let next = q.video_tracks[0].items[4].id.0;
    let few = s.sequence_rate().tick_of(4).0;
    let commands = || {
        vec![
            ("clip.enable", json!({"clips": [clip]})),
            ("clip.speedDuration", json!({"clips": [clip], "speed": 2.0})),
            ("clip.audioGain", json!({"clips": [clip], "mode": "set", "gain": -3.0})),
            ("clip.link", json!({"clips": [clip, sound]})),
            ("clip.group", json!({})),
            ("edit.label", json!({"label": "rose"})),
            ("edit.label.rose", json!({})),
            ("timeline.trim", json!({"clip": clip, "edge": "out", "delta": -few})),
            ("timeline.trim", json!({"clip": clip, "edge": "out", "mode": "ripple", "delta": -few})),
            ("timeline.slip", json!({"clip": clip, "delta": few})),
            ("timeline.slide", json!({"clip": clip, "delta": few})),
            ("timeline.rateStretch", json!({"clip": clip, "edge": "out", "delta": -few})),
            ("timeline.slipLeft", json!({})),
            ("timeline.slideRight", json!({})),
        ]
    };
    let picture = vec![
        ("clip.rename", json!({"clip": clip, "name": "Dunes"})),
        ("clip.scaleToFrameSize", json!({})),
        ("clip.frameHold", json!({"clips": [clip]})),
        ("clip.frameHoldOptions", json!({"clips": [clip], "holdOn": "in"})),
        ("clip.fieldOptions", json!({"clips": [clip], "processing": "alwaysDeinterlace"})),
        ("clip.setTimeInterpolation", json!({"clips": [clip], "mode": "opticalFlow"})),
        ("clip.timeInterpolation.frameBlending", json!({})),
        ("timeline.roll", json!({"left": clip, "right": next, "delta": -few})),
    ];
    let heard = vec![("clip.audioChannels", json!({"clips": [sound], "channels": [0]})), ("clip.rename", json!({"clip": sound, "name": "Wind"}))];
    let with = |picture: bool| {
        move || {
            let (mut s, ..) = film();
            // the music of A2 lies under the whole film: with its sync lock on, no clip above it is ripple trimmed
            s.execute("timeline.setTrack", json!({"track": "A2", "syncLock": false})).unwrap();
            let q = s.active_sequence().unwrap();
            let track = if picture { q.video_tracks[0].id.0 } else { q.audio_tracks[0].id.0 };
            (s, vec![track])
        }
    };
    for (on_picture, own) in [(true, picture), (false, heard)] {
        // the gain is the sound's alone, whichever of the two is named
        let both = commands().into_iter().filter(|(command, _)| !on_picture || *command != "clip.audioGain");
        locked_then_open(with(on_picture), both.chain(own).collect());
    }
    // Remix writes the sound's length; without a new one its properties are only read
    let (mut s, ..) = film();
    s.edit_sequence("remixed", |q, _, _| {
        let (_, it) = q.find_item_mut(ClipId(sound)).unwrap();
        let (target, xfade) = (it.duration, Tick::ZERO);
        Remix { target, segments: 50.0, variations: 50.0, original: target, xfade, pieces: Vec::new() }.store(it);
        Ok(())
    })
    .unwrap();
    lock(&mut s, "A1", true);
    s.execute("clip.remix.properties", json!({"clip": sound})).unwrap();
    for (command, params) in [
        ("clip.remix", json!({"clip": sound, "duration": 508_032_000_000_i64})),
        ("clip.remix.enable", json!({"clip": sound})),
        ("clip.remix.properties", json!({"clip": sound, "segments": 20})),
        ("clip.remix.revert", json!({"clip": sound})),
    ] {
        refused(&mut s, command, &params);
    }
    lock(&mut s, "A1", false);
    s.execute("clip.remix.revert", json!({"clip": sound})).unwrap();
    lock(&mut s, "A1", true);
    // a saved preset shows on its clips: neither they nor the saved presets change
    let presets = s.prefs.audio_mixing.user_presets.clone();
    refused(&mut s, "audioMixing.savePreset", &json!({"clips": [sound], "name": "Wind"}));
    assert_eq!(s.prefs.audio_mixing.user_presets, presets);
    lock(&mut s, "A1", false);
    // a group takes its clips from every track
    s.execute("clip.group", json!({})).unwrap();
    lock(&mut s, "V1", true);
    refused(&mut s, "clip.ungroup", &json!({}));
    lock(&mut s, "V1", false);
    s.execute("clip.ungroup", json!({})).unwrap();
}

/// A clip that is not on the locked track is changed as before, and an item of the project too.
#[test]
fn a_lock_leaves_the_clips_of_other_tracks_open() {
    let (mut s, clip, ..) = film();
    let item = s.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().1.item.0;
    let next = s.active_sequence().unwrap().video_tracks[0].items[4].id.0;
    let few = s.sequence_rate().tick_of(4).0;
    lock(&mut s, "A1", true);
    let kept = s.active_sequence().unwrap().audio_tracks[0].items.clone();
    for (command, params) in [
        ("clip.rename", json!({"clip": clip, "name": "Dunes"})),
        ("clip.rename", json!({"id": item, "name": "Dunes.mp4"})),
        ("edit.label.rose", json!({"clips": [clip]})),
        ("edit.label.teal", json!({"items": [item]})),
        ("clip.setTimeInterpolation", json!({"clips": [clip], "mode": "opticalFlow"})),
        ("timeline.roll", json!({"left": clip, "right": next, "delta": -few})),
    ] {
        s.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    // without Linked Selection a clip is trimmed alone
    s.execute("sequence.linkedSelection", json!({"on": false})).unwrap();
    s.execute("timeline.trim", json!({"clip": clip, "edge": "in", "delta": few})).unwrap();
    assert_eq!(s.active_sequence().unwrap().audio_tracks[0].items, kept);
}

/// The demo film with a title of words and two boxes, all three selected, and the title's track.
fn title() -> (Session, u64, u64) {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    let made = s.execute("graphics.newText", json!({"text": "Good night", "position": [300, 500]})).unwrap();
    let clip = made["clip"].as_u64().unwrap();
    for x in [700, 1400] {
        s.execute("graphics.newRectangle", json!({"clip": clip, "frame": {"x": x, "y": 480, "width": 120, "height": 40}})).unwrap();
    }
    s.execute("timeline.select", json!({"clips": [clip]})).unwrap();
    s.execute("graphics.selectLayer", json!({"clip": clip, "layers": [0, 1, 2]})).unwrap();
    let track = s.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().0.0;
    (s, clip, track)
}

/// A title on a locked track keeps its layers, whichever command would change them.
#[test]
fn a_locked_track_keeps_the_layers_of_its_titles() {
    let (_, clip, _) = title();
    let frame = json!({"x": 100, "y": 100, "width": 200, "height": 80});
    locked_then_open(
        || {
            let (s, _, track) = title();
            (s, vec![track])
        },
        vec![
            ("graphics.setText", json!({"clip": clip, "layer": 0, "text": "Good morning"})),
            ("graphics.set", json!({"clip": clip, "layer": 0, "props": {"fontSize": 61}})),
            ("graphics.setCharStyle", json!({"clip": clip, "layer": 0, "start": 0, "end": 4, "style": {"underline": true}})),
            ("graphics.setTextType", json!({"clip": clip, "layer": 0, "textKind": "paragraph"})),
            ("graphics.newText", json!({"clip": clip, "text": "More"})),
            ("graphics.newShape", json!({"clip": clip, "shape": "ellipse", "frame": frame})),
            ("graphics.newRectangle", json!({"clip": clip, "frame": frame})),
            ("graphics.deleteLayer", json!({"clip": clip, "layer": 1})),
            ("graphics.arrangeLayer", json!({"clip": clip, "layer": 0, "to": "front"})),
            ("graphics.align", json!({"clip": clip, "layers": [0], "horizontal": "left"})),
            ("graphics.alignFrame.left", json!({})),
            ("graphics.distributeHorizontally", json!({})),
            ("graphics.alignTextRight", json!({})),
            ("graphics.fontSizeUp", json!({})),
            ("graphics.leadingUp", json!({})),
            ("graphics.nudgeLeft", json!({})),
            ("graphics.pin", json!({"clip": clip, "layer": 1, "to": "frame"})),
            ("graphics.setRoll", json!({"clip": clip, "mode": "crawlLeft"})),
            ("graphics.setResponsiveTime", json!({"clip": clip, "intro": 127_008_000_000_i64})),
            ("graphics.resetAllParameters", json!({"clip": clip})),
            ("graphics.resetDuration", json!({"clip": clip, "duration": 508_032_000_000_i64})),
            ("graphics.upgradeToSourceGraphic", json!({"clip": clip})),
        ],
    );
    // a new title of its own takes nothing from the locked one
    let (mut s, _, track) = title();
    s.execute("timeline.setTrack", json!({"track": track, "locked": true})).unwrap();
    let kept = s.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().1.clone();
    s.execute("graphics.newText", json!({"text": "Another", "newClip": true})).unwrap();
    assert_eq!(s.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().1, &kept);
}

/// The titles of one source graphic share their layers: a lock over any of them keeps those.
#[test]
fn a_locked_copy_keeps_the_layers_of_its_source_graphic() {
    let (mut s, clip, track) = title();
    let item = s.execute("graphics.upgradeToSourceGraphic", json!({"clip": clip})).unwrap()["item"].clone();
    let end = s.active_sequence().unwrap().duration().0;
    s.execute("sequence.addTracks", json!({"video": 1, "audio": 0})).unwrap();
    let top = s.active_sequence().unwrap().video_tracks.last().unwrap().id.0;
    assert_ne!(top, track);
    s.execute("timeline.place", json!({"item": item, "track": top, "time": end})).unwrap();
    s.execute("timeline.setTrack", json!({"track": top, "locked": true})).unwrap();
    let words = json!({"clip": clip, "layer": 0, "text": "Good morning"});
    refused(&mut s, "graphics.setText", &words);
    // its length is each title's own
    s.execute("graphics.resetDuration", json!({"clip": clip, "duration": 508_032_000_000_i64})).unwrap();
    s.execute("timeline.setTrack", json!({"track": top, "locked": false})).unwrap();
    s.execute("graphics.setText", words).unwrap();
}

/// The Clip Mixer moves nothing on a locked track, and a pass leaves out one that is locked before it
/// starts or before it ends.
#[test]
fn a_clip_mixer_pass_leaves_locked_tracks_out() {
    let (mut s, _, sound, _) = film();
    let level = |s: &Session| s.active_sequence().unwrap().find_item(ClipId(sound)).unwrap().1.effects.clone();
    let kept = level(&s);
    let q = s.active_sequence().unwrap();
    let (a1, it) = (q.audio_tracks[0].id, q.audio_tracks[0].items[3].range());
    let (from, to) = (it.start.0 + it.duration.0 / 4, it.start.0 + it.duration.0 / 2);
    let touch = json!({"track": "A1", "lane": "clip.volume", "value": -9.0, "time": from});
    let release = json!({"track": "A1", "lane": "clip.volume", "time": from});
    let held = |s: &Session| s.previews.live.get(a1, "clip.volume").is_some();

    lock(&mut s, "A1", true);
    refused(&mut s, "clipMixer.touch", &touch);
    assert!(!held(&s), "nothing is heard of a refused touch");
    // locked while the fader is held: letting go writes nothing
    lock(&mut s, "A1", false);
    s.execute("clipMixer.touch", touch.clone()).unwrap();
    lock(&mut s, "A1", true);
    refused(&mut s, "clipMixer.release", &release);
    assert!(!held(&s) && level(&s) == kept);

    s.execute("clipMixer.setMode", json!({"track": "A1", "mode": "write"})).unwrap();
    let started = s.execute("mixer.recordStart", json!({"time": from})).unwrap();
    assert_eq!(started["writing"], 0, "the track is locked");
    s.execute("mixer.recordStop", json!({"time": to})).unwrap();
    assert_eq!(level(&s), kept);

    lock(&mut s, "A1", false);
    s.execute("mixer.recordStart", json!({"time": from})).unwrap();
    s.execute("clipMixer.touch", touch.clone()).unwrap();
    lock(&mut s, "A1", true);
    let undo = s.history.undo.len();
    let stopped = s.execute("mixer.recordStop", json!({"time": to})).unwrap();
    assert_eq!((&stopped["lanes"], s.history.undo.len()), (&json!(0), undo), "nothing to write, nothing to undo");
    assert_eq!(level(&s), kept, "locked during the pass");

    lock(&mut s, "A1", false);
    s.execute("clipMixer.setMode", json!({"track": "A1", "mode": "write"})).unwrap();
    s.execute("mixer.recordStart", json!({"time": from})).unwrap();
    s.execute("clipMixer.touch", touch).unwrap();
    s.execute("mixer.recordStop", json!({"time": to})).unwrap();
    assert_ne!(level(&s), kept, "an open track takes the pass");
}

/// The Clip Mixer writes its `track`, and the lock is asked of that one. A `strip`, the Audio Track Mixer's
/// word, is refused alone and beside a `track`, whichever tracks they are, with nothing changed.
#[test]
fn a_clip_mixer_touch_asks_the_lock_of_the_track_it_writes() {
    let (mut s, _, _, _) = film();
    let q = s.active_sequence().unwrap();
    let (a1, a2) = (q.audio_tracks[0].id, q.audio_tracks[1].id);
    let music = q.audio_tracks[1].items[0].id.0;
    lock(&mut s, "A1", true);
    let held = |s: &Session| [a1, a2].map(|track| s.previews.live.get(track, "clip.volume").is_some());
    let values = |more: Value| {
        let mut touch = json!({"lane": "clip.volume", "value": -9.0, "time": 0});
        touch.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        touch
    };
    let before = kdm_model::file::encode(&s.project);
    let named = [
        json!({"strip": "A2"}),
        json!({"strip": a2.0}),
        json!({"strip": null}),
        json!({"track": "A2", "strip": "A1"}),
        json!({"track": "A1", "strip": "A2"}),
        json!({"track": "A2", "strip": a2.0}),
    ];
    for named in named {
        for command in ["clipMixer.touch", "clipMixer.release", "clipMixer.setMode"] {
            let mut params = values(named.clone());
            params["mode"] = json!("write");
            let error = s.execute(command, params).expect_err(command).to_string();
            assert!(error.contains("takes `track`") && error.contains("not `strip`"), "{command} {named}: {error}");
        }
        let mut params = values(named.clone());
        params["clip"] = json!(music);
        let error = s.execute("clipMixer.set", params).expect_err("clipMixer.set").to_string();
        assert!(error.contains("takes `clip`") && error.contains("not `strip`"), "clipMixer.set {named}: {error}");
        assert!(kdm_model::file::encode(&s.project) == before, "clipMixer.set {named} changed the film");
        assert_eq!(held(&s), [false, false], "nothing is heard of a refused touch");
    }
    assert!(s.state.clip_mixer_modes.is_empty());
    for track in [json!("A1"), json!(a1.0)] {
        refused(&mut s, "clipMixer.touch", &values(json!({"track": track})));
    }
    assert_eq!(held(&s), [false, false]);
    s.execute("clipMixer.touch", values(json!({"track": "A2"}))).unwrap();
    assert_eq!(held(&s), [false, true]);
    assert!(kdm_model::file::encode(&s.project) == before);
}

/// The lock is asked of the clips a command changes, found as the command finds them, whatever else a call
/// names: what it does not read cannot open a locked track.
#[test]
fn a_lock_is_asked_of_the_clips_a_command_changes() {
    let start = || {
        let mut s = Session::default();
        s.execute("sequence.new", json!({"name": "Cut", "video": 2, "audio": 2})).unwrap();
        let item = s.execute("item.newBarsAndTone", json!({"duration": 254_016_000_000_i64})).unwrap()["item"].clone();
        for (video, audio) in [("V1", "A1"), ("V2", "A2")] {
            s.execute("timeline.place", json!({"item": item, "track": video, "audioTrack": audio, "time": 0})).unwrap();
        }
        let q = s.active_sequence().unwrap();
        let sounds = [0, 1].map(|track| q.audio_tracks[track].items[0].id.0);
        s.execute("sequence.linkedSelection", json!({"on": false})).unwrap();
        s.execute("timeline.select", json!({"clips": [sounds[0]]})).unwrap();
        lock(&mut s, "A1", true);
        (s, sounds)
    };
    let (_, [locked, open]) = start();
    // the clip selected is on A1, and the call names one on A2: the first four take a list of clips, and
    // a renamed clip is named by `clip` or an item by its number
    for (command, params, error) in [
        ("clip.audioGain", json!({"clip": open, "mode": "set", "gain": -6.0}), "takes `clips`"),
        ("preset.apply", json!({"clip": open, "preset": "Blur In"}), "takes `clips`"),
        ("edit.label.rose", json!({"clip": open}), "takes `clips`"),
        ("clip.audioChannels", json!({"clip": open, "channels": [0]}), "takes `clips`"),
        ("clip.rename", json!({"clips": [open], "name": "Wind"}), "track is locked"),
        ("clip.rename", json!({"id": "none", "name": "Wind"}), "track is locked"),
    ] {
        let (mut s, _) = start();
        let kept = kdm_model::file::encode(&s.project);
        let why = s.execute(command, params).expect_err(command).to_string();
        assert!(why.contains(error), "{command}: {why}");
        assert!(kdm_model::file::encode(&s.project) == kept, "{command} changed a clip");
    }
    // named in the list, the clip on A2 is changed, and the one on A1 refused
    let (mut s, _) = start();
    refused(&mut s, "clip.audioGain", &json!({"clips": [locked], "mode": "set", "gain": -6.0}));
    s.execute("clip.audioGain", json!({"clips": [open], "mode": "set", "gain": -6.0})).unwrap();
    let gain = |s: &Session, clip: u64| s.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().1.gain;
    assert_eq!((gain(&s, locked), gain(&s, open)), (0.0, -6.0));

    // a shape goes to the title named: it has no `newClip`, which is for text
    let (mut s, clip, track) = title();
    s.execute("timeline.setTrack", json!({"track": track, "locked": true})).unwrap();
    for (command, more) in [("graphics.newRectangle", json!({})), ("graphics.newPolygon", json!({"sides": 5})), ("graphics.newShape", json!({}))] {
        let mut params = json!({"clip": clip, "newClip": true});
        params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        refused(&mut s, command, &params);
    }
}

/// A command that works on what is selected takes no clip: naming one on an open track neither opens the lock of
/// the selected one nor changes the wrong clip.
#[test]
fn a_command_of_the_selection_refuses_a_clip_named_in_its_call() {
    for locked in [true, false] {
        // the title is selected, and the call names one on another track
        let (mut s, clip, track) = title();
        let made = s.execute("graphics.newText", json!({"text": "Another", "newClip": true})).unwrap();
        let other = made["clip"].as_u64().unwrap();
        s.execute("timeline.select", json!({"clips": [clip]})).unwrap();
        s.execute("graphics.selectLayer", json!({"clip": clip, "layers": [0]})).unwrap();
        let on = s.active_sequence().unwrap().find_item(ClipId(other)).unwrap().0.0;
        assert_ne!(on, track, "the titles are on two tracks");
        s.execute("timeline.setTrack", json!({"track": track, "locked": locked})).unwrap();
        for command in [
            "graphics.fontSizeUp",
            "graphics.leadingDown5",
            "graphics.alignTextRight",
            "graphics.nudgeLeft",
            "timeline.nudgeRight",
            "timeline.nudgeUp",
            "timeline.slipLeft",
            "timeline.slideRight5",
            "clip.volumeUp",
            "clip.nudgeVolumeDown3",
            "clip.group",
            "clip.ungroup",
            "clip.scaleToFrameSize",
            "edit.cut",
            "edit.copy",
        ] {
            for params in [json!({"clip": other}), json!({"clips": [other]})] {
                let (kept, undo, copied) = (kdm_model::file::encode(&s.project), s.history.undo.len(), s.state.clipboard.len());
                let why = s.execute(command, params).expect_err(command).to_string();
                assert!(why.contains("takes no parameters, not `clip"), "{command}: {why}");
                assert!(kdm_model::file::encode(&s.project) == kept, "{command} changed the film");
                assert_eq!((s.history.undo.len(), s.state.clipboard.len()), (undo, copied), "{command}");
            }
        }
        // without it, the selected title is changed when its track is open
        assert_eq!(s.execute("graphics.fontSizeUp", json!({"clip": null})).is_ok(), !locked);
    }
}

/// Scaling the Motion of a sequence with its frame size changes the clips of every video track: a locked
/// one in the way is named, and nothing changes, the size neither.
#[test]
fn a_frame_size_that_scales_motion_waits_for_locked_tracks() {
    let (mut s, clip, ..) = film();
    let motion = |s: &Session| json!(s.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().1.effect("motion"));
    let size = |s: &Session| (s.active_sequence().unwrap().settings.width, s.active_sequence().unwrap().settings.height);
    let (kept, old) = (motion(&s), size(&s));
    let half = json!({"width": old.0 / 2, "height": old.1 / 2, "scaleMotion": true});
    // sounds have no Motion
    for track in ["V1", "A1"] {
        lock(&mut s, track, true);
    }
    let undo = s.history.undo.len();
    let why = s.execute("sequence.settings", half.clone()).unwrap_err().to_string();
    assert!(why.contains("locked tracks: V1; unlock"), "{why}");
    assert_eq!((motion(&s), size(&s), s.history.undo.len()), (kept.clone(), old, undo));
    // the same size scales nothing, and without `scaleMotion` the clips stay as they are
    s.execute("sequence.settings", json!({"width": old.0, "height": old.1, "scaleMotion": true, "name": "Reel"})).unwrap();
    s.execute("sequence.settings", json!({"width": old.0 / 2, "height": old.1 / 2})).unwrap();
    assert_eq!((motion(&s), size(&s)), (kept.clone(), (old.0 / 2, old.1 / 2)));
    s.execute("edit.undo", json!({})).unwrap();
    lock(&mut s, "V1", false);
    s.execute("sequence.settings", half).unwrap();
    assert_ne!(motion(&s), kept);
}

/// Replacing a font goes over the titles and captions of every sequence: a locked track with one that uses
/// it is named, and the font stays everywhere. A locked track without it is not in the way.
#[test]
fn replacing_a_font_waits_for_locked_tracks() {
    let (mut s, clip, track) = title();
    s.execute("graphics.set", json!({"clip": clip, "layer": 0, "props": {"fontFamily": "Noto Serif"}})).unwrap();
    let label = kition_film_edit::track_label(s.active_sequence().unwrap(), kition_film_project::TrackId(track));
    let sequence = s.project.item(s.state.active_sequence.unwrap()).unwrap().name.clone();
    s.execute("timeline.setTrack", json!({"track": track, "locked": true})).unwrap();
    let swap = json!({"from": "Noto Serif", "to": "JetBrains Mono"});
    let stays = |s: &mut Session, name: &str| {
        let kept = kdm_model::file::encode(&s.project);
        let why = s.execute("file.replaceFonts", swap.clone()).unwrap_err().to_string();
        assert!(why.contains(&format!("locked tracks: {name}; unlock")), "{why}");
        assert!(kdm_model::file::encode(&s.project) == kept);
    };
    stays(&mut s, &label);
    assert_eq!(s.execute("file.replaceFonts", json!({"from": "Didot", "to": "JetBrains Mono"})).unwrap(), json!({"replaced": 0}));
    // from another sequence the track is named with its own
    s.execute("sequence.new", json!({"name": "Short", "video": 1, "audio": 1})).unwrap();
    s.execute("caption.newTrack", json!({})).unwrap();
    s.execute("caption.setStyle", json!({"track": "C1", "fontFamily": "Noto Serif"})).unwrap();
    stays(&mut s, &format!("{label} of {sequence}"));
    s.execute("caption.setTrack", json!({"track": "C1", "locked": true})).unwrap();
    s.edit("open", |p, _| {
        let sequences: Vec<_> = p.sequences().map(|item| item.id).collect();
        for id in sequences {
            p.sequence_mut(id).unwrap().all_tracks_mut().for_each(|track| track.locked = false);
        }
        Ok(())
    })
    .unwrap();
    stays(&mut s, "C1");
    s.execute("caption.setTrack", json!({"track": "C1", "locked": false})).unwrap();
    assert_eq!(s.execute("file.replaceFonts", swap.clone()).unwrap(), json!({"replaced": 2}));
}

/// The style of a locked caption track stays, all of it and each part, and the refusal names the track. Another
/// caption track takes its style, and an unlocked one too.
#[test]
fn a_locked_caption_track_keeps_its_style() {
    let (mut s, _, _) = title();
    let empty = s.active_sequence().unwrap().caption_tracks.len();
    for _ in 0..2 {
        s.execute("caption.newTrack", json!({})).unwrap();
    }
    let [styled, other] = [1, 2].map(|more| format!("C{}", empty + more));
    s.execute("caption.setStyle", json!({"track": styled, "fontSize": 40})).unwrap();
    s.execute("caption.setTrack", json!({"track": styled, "locked": true})).unwrap();
    for params in [json!({"track": styled, "fontSize": 60}), json!({"track": styled, "reset": true}), json!({"track": styled})] {
        let (kept, undo) = (kdm_model::file::encode(&s.project), s.history.undo.len());
        let why = s.execute("caption.setStyle", params).unwrap_err().to_string();
        assert!(why.contains(&format!("locked tracks: {styled}; unlock")), "{why}");
        assert!(kdm_model::file::encode(&s.project) == kept);
        assert_eq!(s.history.undo.len(), undo);
    }
    let sizes = |s: &Session| s.active_sequence().unwrap().caption_tracks[empty..].iter().map(|track| track.style.size).collect::<Vec<_>>();
    s.execute("caption.setStyle", json!({"track": other, "fontSize": 50})).unwrap();
    assert_eq!(sizes(&s), [40.0, 50.0]);
    s.execute("caption.setTrack", json!({"track": styled, "locked": false})).unwrap();
    s.execute("caption.setStyle", json!({"track": styled, "fontSize": 60})).unwrap();
    assert_eq!(sizes(&s), [60.0, 50.0]);
}

/// A locked caption track is not deleted while captions are on it, and the refusal names it. An empty one has
/// nothing to keep, and another track goes.
#[test]
fn a_locked_caption_track_keeps_its_captions() {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"name": "Cut"})).unwrap();
    for _ in 0..3 {
        let track = s.execute("caption.newTrack", json!({})).unwrap()["track"].clone();
        s.execute("caption.add", json!({"track": track, "time": 0, "text": "Hello"})).unwrap();
    }
    let ids: Vec<_> = s.active_sequence().unwrap().caption_tracks.iter().map(|track| track.id.0).collect();
    s.execute("caption.setTrack", json!({"track": "C1", "locked": true})).unwrap();
    // by its place, by its id, and as the first one without a name
    for params in [json!({"track": "C1"}), json!({"track": ids[0]}), json!({})] {
        let (kept, undo) = (kdm_model::file::encode(&s.project), s.history.undo.len());
        let why = s.execute("caption.deleteTrack", params).unwrap_err().to_string();
        assert!(why.contains("locked tracks: C1; unlock"), "{why}");
        assert!(kdm_model::file::encode(&s.project) == kept);
        assert_eq!(s.history.undo.len(), undo);
    }
    let left = |s: &Session| s.active_sequence().unwrap().caption_tracks.iter().map(|track| track.id.0).collect::<Vec<_>>();
    s.execute("caption.deleteTrack", json!({"track": "C2"})).unwrap();
    assert_eq!(left(&s), [ids[0], ids[2]]);
    let empty = s.execute("caption.newTrack", json!({})).unwrap()["track"].clone();
    s.execute("caption.setTrack", json!({"track": empty, "locked": true})).unwrap();
    s.execute("caption.deleteTrack", json!({"track": empty})).unwrap();
    s.execute("caption.setTrack", json!({"track": "C1", "locked": false})).unwrap();
    s.execute("caption.deleteTrack", json!({"track": "C1"})).unwrap();
    assert_eq!(left(&s), [ids[2]]);
}
