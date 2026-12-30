//! Tests of the Edit / Clip / File menu commands (`clip_ops`): each one executes, checks the
//! result, undoes / redoes where it edits, and checks its disabled state.

use kition_film_project::{AudioChannels, FieldProcessing, ItemId, ItemKind, Label, TimeInterpolation, TrackItem};
use kition_media_time::{TICKS_PER_SECOND, Tick};
use serde_json::json;

use crate::Session;
use crate::media_test_util::tmp_dir;

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

#[test]
fn n24_subclip_placement_uses_parent_dimensions_for_its_visible_picture() {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 1, "audio": 0})).unwrap();
    let parent = s.execute("item.newColorMatte", json!({"color": {"rgb": "#FF0000"}, "duration": 508032000000_i64})).unwrap()["item"].clone();
    let subclip = s.execute("clip.makeSubclip", json!({"id": parent, "startFrame": 12, "endFrame": 24})).unwrap()["item"].clone();
    s.execute("timeline.place", json!({"item": subclip, "time": 0})).unwrap();
    for frame in [0, 6, 11] {
        let (w, h, pixels) = crate::media_test_util::frame_rgba(&mut s, frame, 1.0);
        let center = (h / 2 * w + w / 2) * 4;
        assert_eq!(&pixels[center..center + 4], &[255, 0, 0, 255], "subclip frame {frame} must show its red parent");
    }
}

#[test]
fn n25_subclip_placement_keeps_linked_parent_audio() {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 1, "audio": 1})).unwrap();
    let parent = s.execute("item.newBarsAndTone", json!({"duration": 508032000000_i64})).unwrap()["item"].clone();
    let subclip = s.execute("clip.makeSubclip", json!({"id": parent, "startFrame": 12, "endFrame": 24})).unwrap()["item"].clone();
    s.execute("timeline.place", json!({"item": subclip, "time": 0})).unwrap();
    let seq = s.active_sequence().unwrap();
    assert_eq!(seq.video_tracks[0].items.len(), 1);
    assert_eq!(seq.audio_tracks[0].items.len(), 1, "subclip retains the parent's audio");
    let video = &seq.video_tracks[0].items[0];
    let audio = &seq.audio_tracks[0].items[0];
    assert!(video.link.is_some());
    assert_eq!(video.link, audio.link);
    assert_eq!((video.source_in, video.duration), (audio.source_in, audio.duration));
    let provider = s.media.provider(s.project.clone(), s.services.clone());
    let mixed = kition_film_render::audio::mix_sequence(&s.project, seq, 0, 24_000, &provider);
    let energy: f32 = mixed.channels[0].iter().map(|sample| sample * sample).sum();
    assert!(energy / mixed.channels[0].len() as f32 > 0.001, "the subclip's real audio must be audible");
}

#[test]
fn n32_audio_only_subclip_placement_inherits_channel_mapping_and_renders_the_selected_channel() {
    let root = tmp_dir("audio-subclip-routing");
    let path = root.join("two-channels.wav");
    let samples: Vec<f32> = (0..96_000)
        .flat_map(|i| {
            let t = i as f32 / 48_000.0;
            [0.4 * (std::f32::consts::TAU * 440.0 * t).sin(), 0.2 * (std::f32::consts::TAU * 880.0 * t).sin()]
        })
        .collect();
    std::fs::write(&path, kition_media_source::wav::write_wav16(&samples, 2, 48_000)).unwrap();
    let mut s = Session::default();
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 1, "audio": 1})).unwrap();
    let parent = s.execute("file.import", json!({"paths": [path.to_string_lossy()]})).unwrap()["items"][0].clone();
    s.execute("project.select", json!({"items": [parent]})).unwrap();
    s.execute("clip.audioChannels", json!({"format": "mono", "clips": [[1]]})).unwrap();
    let item = s.execute("clip.makeSubclip", json!({"id": parent, "start": TICKS_PER_SECOND / 2, "end": TICKS_PER_SECOND})).unwrap()["item"].clone();
    let before = s.history.undo.len();
    s.execute("timeline.place", json!({"item": item, "track": "A1", "time": 0})).unwrap();
    let seq = s.active_sequence().unwrap();
    assert!(seq.video_tracks[0].items.is_empty());
    assert_eq!(seq.audio_tracks[0].items.len(), 1);
    let clip = &seq.audio_tracks[0].items[0];
    assert_eq!(clip.source_channels, [1]);
    assert_eq!((clip.source_in, clip.duration), (Tick(TICKS_PER_SECOND / 2), Tick(TICKS_PER_SECOND / 2)));
    assert_eq!(s.history.undo.len(), before + 1);
    let provider = s.media.provider(s.project.clone(), s.services.clone());
    let mixed = kition_film_render::audio::mix_sequence(&s.project, seq, 0, 24_000, &provider);
    for channel in &mixed.channels {
        let amplitude = |frequency: f64| {
            let (sin, cos) = channel.iter().enumerate().fold((0.0, 0.0), |(sin, cos), (i, sample)| {
                let phase = std::f64::consts::TAU * frequency * i as f64 / 48_000.0;
                (sin + f64::from(*sample) * phase.sin(), cos + f64::from(*sample) * phase.cos())
            });
            2.0 * sin.hypot(cos) / channel.len() as f64
        };
        assert!(amplitude(880.0) > 0.1, "the selected right channel is audible");
        assert!(amplitude(440.0) < 0.001, "the excluded left channel stays absent");
    }
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.active_sequence().unwrap().audio_tracks[0].items.is_empty());
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(s.active_sequence().unwrap().audio_tracks[0].items[0].source_channels, [1]);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn n33_invalid_audio_channel_numbers_never_wrap_or_disappear_from_the_requested_map() {
    for timeline in [false, true] {
        let mut s = Session::default();
        s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 1, "audio": 1})).unwrap();
        let item = s.execute("item.newBarsAndTone", json!({"duration": 254016000000_i64})).unwrap()["item"].clone();
        s.execute("timeline.place", json!({"item": item, "time": 0})).unwrap();
        let audio = s.active_sequence().unwrap().audio_tracks[0].items[0].id;
        s.execute("project.select", json!({"items": if timeline { json!([]) } else { json!([item]) }})).unwrap();
        s.execute("timeline.select", json!({"clips": [audio.0]})).unwrap();
        let before_project = s.project.clone();
        let before = kdm_model::file::encode(&s.project);
        let history = s.history.undo.len();
        for channel in [json!(65_536), json!(u64::MAX), json!(2), json!(-1), json!(0.5), json!("1"), serde_json::Value::Null] {
            let params = if timeline { json!({"channels": [channel]}) } else { json!({"format": "mono", "clips": [[channel]]}) };
            assert!(s.execute("clip.audioChannels", params.clone()).is_err(), "invalid channel must be refused: {params}");
            assert_eq!(kdm_model::file::encode(&s.project), before);
            assert_eq!(s.history.undo.len(), history);
        }
        let valid = if timeline { json!({"channels": [1]}) } else { json!({"format": "mono", "clips": [[1]]}) };
        s.execute("clip.audioChannels", valid).unwrap();
        assert_eq!(s.history.undo.len(), history + 1);
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(kdm_model::file::encode(&crate::ignoring_next_id((*s.project).clone(), &before_project)), before);
        s.execute("edit.redo", json!({})).unwrap();
        if timeline {
            assert_eq!(s.active_sequence().unwrap().audio_tracks[0].items[0].source_channels, [1]);
        } else {
            let media = s.project.item(ItemId(item.as_u64().unwrap())).unwrap().as_media().unwrap();
            assert_eq!(media.interpret.audio_channels.as_ref().unwrap().clips, [vec![1]]);
        }
    }
}

#[test]
fn n34_subclip_replacement_updates_both_linked_streams_and_inherits_audio_mapping() {
    for command in ["clip.replaceFromBin", "clip.replaceFromSource", "clip.replaceFromSourceMatchFrame"] {
        let mut s = Session::default();
        s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 1, "audio": 1})).unwrap();
        let old = s.execute("item.newBarsAndTone", json!({"duration": 127008000000_i64})).unwrap()["item"].clone();
        s.execute("timeline.place", json!({"item": old, "time": 0})).unwrap();
        let parent = s.execute("item.newBarsAndTone", json!({"duration": 508032000000_i64})).unwrap()["item"].clone();
        s.execute("project.select", json!({"items": [parent]})).unwrap();
        s.execute("clip.audioChannels", json!({"format": "mono", "clips": [[1]]})).unwrap();
        let item = s.execute("clip.makeSubclip", json!({"id": parent, "startFrame": 12, "endFrame": 36})).unwrap()["item"].clone();
        s.execute("source.open", json!({"id": item})).unwrap();
        let video = s.active_sequence().unwrap().video_tracks[0].items[0].id;
        s.execute("timeline.select", json!({"clips": [video.0], "linked": true})).unwrap();
        let before_project = s.project.clone();
        let before = kdm_model::file::encode(&s.project);
        let history = s.history.undo.len();
        let result = s.execute(command, json!({"item": item})).unwrap();
        assert_eq!(result["clips"].as_array().unwrap().len(), 2, "{command} must replace linked sound too");
        let seq = s.active_sequence().unwrap();
        for clip in seq.all_tracks().flat_map(|t| &t.items) {
            assert_eq!(clip.item.0, item.as_u64().unwrap());
            assert_eq!(clip.source_in, Tick(TICKS_PER_SECOND / 2));
        }
        assert_eq!(seq.audio_tracks[0].items[0].source_channels, [1]);
        assert_eq!(s.history.undo.len(), history + 1);
        let after_project = s.project.clone();
        let after = kdm_model::file::encode(&s.project);
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(kdm_model::file::encode(&crate::ignoring_next_id((*s.project).clone(), &before_project)), before);
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(kdm_model::file::encode(&crate::ignoring_next_id((*s.project).clone(), &after_project)), after);
    }
}

#[test]
fn n36_replacing_linked_media_cannot_bypass_a_locked_picture_or_sound_track() {
    for command in ["clip.replaceFromBin", "clip.replaceFromSource", "clip.replaceFromSourceMatchFrame"] {
        for locked in ["V1", "A1"] {
            let mut s = Session::default();
            s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 1, "audio": 1})).unwrap();
            let old = s.execute("item.newBarsAndTone", json!({"duration": 127008000000_i64})).unwrap()["item"].clone();
            let placed = s.execute("timeline.place", json!({"item": old, "time": 0})).unwrap()["clips"].clone();
            let item = s.execute("item.newBarsAndTone", json!({"duration": 254016000000_i64})).unwrap()["item"].clone();
            s.execute("source.open", json!({"id": item})).unwrap();
            s.execute("timeline.setTrack", json!({"track": locked, "locked": true})).unwrap();
            let before = kdm_model::file::encode(&s.project);
            let history = s.history.undo.len();
            let params = json!({"item": item, "clips": placed});
            let error = s.execute(command, params.clone()).unwrap_err().to_string();
            assert!(error.contains("locked"), "{command}: {error}");
            assert_eq!(kdm_model::file::encode(&s.project), before);
            assert_eq!(s.history.undo.len(), history);
            s.execute("timeline.setTrack", json!({"track": locked, "locked": false})).unwrap();
            let result = s.execute(command, params).unwrap();
            assert_eq!(result["clips"].as_array().unwrap().len(), 2);
            for clip in s.active_sequence().unwrap().all_tracks().flat_map(|track| &track.items) {
                assert_eq!(clip.item.0, item.as_u64().unwrap());
            }
        }
    }
}

fn item_named(s: &Session, name: &str) -> ItemId {
    s.project.items.values().find(|i| i.name == name).map(|i| i.id).unwrap_or_else(|| panic!("no item {name}"))
}

fn v1(s: &Session) -> Vec<TrackItem> {
    s.active_sequence().unwrap().video_tracks[0].items.clone()
}

fn clip(s: &Session, id: u64) -> TrackItem {
    s.active_sequence().unwrap().find_item(kition_film_project::ClipId(id)).unwrap().1.clone()
}

fn select(s: &mut Session, clips: &[u64]) {
    s.execute("timeline.select", json!({"clips": clips})).unwrap();
}

fn menu_of(id: &str) -> Vec<&'static str> {
    crate::commands::find(id).unwrap_or_else(|| panic!("no command {id}")).menu.to_vec()
}

fn f64_param(it: &TrackItem, effect: &str, param: &str) -> f64 {
    it.effect(effect).unwrap().param(param).unwrap().value.as_f64().unwrap()
}

#[test]
fn label_menu_order_and_shortcuts_are_the_registered_ones() {
    let ids: Vec<&str> = crate::commands::command_specs().iter().map(|c| c.id).collect();
    let pos = |id: &str| ids.iter().position(|x| *x == id).unwrap_or_else(|| panic!("{id} missing"));
    // Edit ▸ Label: Select Label Group, then the 16 colours in this order
    let label: Vec<&str> = crate::commands::command_specs().iter().filter(|c| c.menu == ["Edit", "Label"]).map(|c| c.label).collect();
    assert_eq!(label[0], "Select Label Group");
    assert_eq!(&label[1..], Label::ALL.iter().map(|l| l.name()).collect::<Vec<_>>().as_slice());
    assert!(crate::commands::find("edit.label").unwrap().menu.is_empty(), "the parameterised label command is for agents only");
    assert_eq!(pos("edit.pasteAttributes"), pos("edit.pasteInsert") + 1);
    assert_eq!(pos("edit.removeAttributes"), pos("edit.pasteAttributes") + 1);
    assert_eq!(pos("edit.selectAllMatching"), pos("edit.selectAll") + 1);
    assert!(pos("edit.removeUnused") > pos("edit.label.yellow") && pos("edit.consolidateDuplicates") == pos("edit.removeUnused") + 1);
    assert_eq!(pos("sequence.newFromClip"), pos("sequence.new") + 1);
    assert_eq!(pos("bin.addFromSelection"), pos("bin.add") + 1);
    // Close Project, Close All Projects, Close All Other Projects, Save
    assert_eq!(pos("file.closeProject") + 3, pos("file.save"));
    assert_eq!(pos("file.saveAll"), pos("file.saveCopy") + 1, "Save a Copy, Save All");
    assert_eq!(menu_of("clip.timeInterpolation.opticalFlow"), ["Clip", "Video Options", "Time Interpolation"]);
    assert_eq!(menu_of("clip.audioGain"), ["Clip", "Audio Options"]);
    assert_eq!(menu_of("clip.replaceFromSourceMatchFrame"), ["Clip", "Replace With Clip"]);
    // Video Options in this order
    let vo: Vec<&str> = crate::commands::command_specs().iter().filter(|c| c.menu.get(1) == Some(&"Video Options")).map(|c| c.label).collect();
    assert_eq!(
        vo,
        [
            "Frame Hold Options…",
            "Add Frame Hold",
            "Insert Frame Hold Segment",
            "Field Options…",
            "Frame Sampling",
            "Frame Blending",
            "Optical Flow",
            "Scale to Frame Size",
            "Fit to frame",
            "Fill frame"
        ]
    );
    let sc = |id: &str| crate::commands::find(id).unwrap().shortcut;
    assert_eq!(sc("edit.pasteAttributes"), Some("Cmd+Alt+V"));
    assert_eq!(sc("clip.makeSubclip"), Some("Cmd+U"));
    assert_eq!(sc("clip.audioChannels"), Some("Shift+G"));
    assert_eq!(sc("bin.addFromSelection"), Some("Shift+B"));
    assert_eq!(sc("file.closeProject"), Some("Cmd+Shift+W"));
    // every id is unique
    let mut sorted = ids.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), ids.len());
}

#[test]
fn label_commands_and_select_label_group() {
    let mut s = demo();
    assert!(s.execute("edit.label.rose", json!({})).is_err(), "disabled with nothing selected");
    let c = v1(&s)[0].id.0;
    select(&mut s, &[c]);
    s.execute("edit.label.rose", json!({})).unwrap();
    assert_eq!(clip(&s, c).label, Label::Rose);
    assert_eq!(s.history.undo.last().unwrap().0, "Label Rose");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(clip(&s, c).label, Label::Iris);
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(clip(&s, c).label, Label::Rose);
    // project items too
    let item = item_named(&s, "Ocean_Sunset.mp4");
    s.state.selection.clear();
    s.execute("project.select", json!({"items": [item.0]})).unwrap();
    s.execute("edit.label.teal", json!({})).unwrap();
    assert_eq!(s.project.item(item).unwrap().label, Label::Teal);
    // Select Label Group (project): every Iris item comes along with the Teal one? No: only Teal.
    s.execute("edit.selectLabelGroup", json!({})).unwrap();
    assert_eq!(s.state.project_selection, vec![item]);
    s.execute("project.select", json!({"items": [item_named(&s, "Aurora_Timelapse.mp4").0]})).unwrap();
    let r = s.execute("edit.selectLabelGroup", json!({})).unwrap();
    assert_eq!(r["items"].as_array().unwrap().len(), 5, "the other five Iris footage items: {r}");
    // Select Label Group (timeline): the Mango overlay alone, the Iris clips together
    s.state.project_selection.clear();
    let ov = s.active_sequence().unwrap().video_tracks[1].items[0].id.0;
    s.state.selection = vec![kition_film_project::ClipId(ov)];
    s.execute("edit.selectLabelGroup", json!({})).unwrap();
    assert_eq!(s.state.selection.len(), 1);
}

#[test]
fn select_all_matching_selects_every_use_of_the_source() {
    let mut s = demo();
    let c = v1(&s)[4].clone();
    select(&mut s, &[c.id.0]);
    s.execute("edit.selectAllMatching", json!({})).unwrap();
    let q = s.active_sequence().unwrap();
    assert_eq!(s.state.selection.len(), 3, "V1 clip, its audio and the V2 overlay of the same source");
    assert!(s.state.selection.iter().all(|x| q.find_item(*x).unwrap().1.item == c.item));
    s.state.selection.clear();
    assert!(s.execute("edit.selectAllMatching", json!({})).is_err());
}

#[test]
fn paste_attributes_with_scaled_keyframes_and_remove_attributes() {
    let mut s = demo();
    let (a, b) = (v1(&s)[0].clone(), v1(&s)[2].clone());
    s.execute("effect.setParam", json!({"clip": a.id.0, "effect": "motion", "param": "rotation", "value": 30.0})).unwrap();
    s.execute("effect.setParam", json!({"clip": a.id.0, "effect": "opacity", "param": "opacity", "value": 0.4})).unwrap();
    s.execute("timeline.select", json!({"clips": [a.id.0]})).unwrap();
    s.execute("effect.apply", json!({"clips": [a.id.0], "effect": "gaussianBlur"})).unwrap();
    // animate scale over the whole of clip A (media time keyframes)
    let a_now = clip(&s, a.id.0);
    {
        let mut p = (*s.project).clone();
        let seq = s.state.active_sequence.unwrap();
        let it = p.sequence_mut(seq).unwrap().find_item_mut(a.id).unwrap().1;
        let sc = it.effect_mut("motion").unwrap().param_mut("scale").unwrap();
        sc.put_keyframe(a_now.source_in, kition_film_project::ParamValue::Float(1.0));
        sc.put_keyframe(a_now.source_out(), kition_film_project::ParamValue::Float(2.0));
        s.project = std::sync::Arc::new(p);
    }
    select(&mut s, &[a.id.0]);
    s.execute("edit.copy", json!({})).unwrap();
    s.state.selection.clear();
    assert!(s.execute("edit.pasteAttributes", json!({})).is_err(), "nothing selected");
    select(&mut s, &[b.id.0]);
    let r = s.execute("edit.pasteAttributes", json!({"opacity": false})).unwrap();
    assert_eq!(r["clips"], 1, "video only; the audio partner has nothing different to paste: {r}");
    let got = clip(&s, b.id.0);
    assert_eq!(f64_param(&got, "motion", "rotation"), 30.0);
    assert_eq!(f64_param(&got, "opacity", "opacity"), 1.0, "opacity left alone");
    assert!(got.effect("gaussianBlur").is_some());
    let kf: Vec<Tick> = got.effect("motion").unwrap().param("scale").unwrap().keyframes.iter().map(|k| k.time).collect();
    assert_eq!(kf, vec![got.source_in, got.source_out()], "Scale Attribute Times fits A's keyframes to B");
    // without scaling, keyframes keep their distance from the clip start
    s.execute("edit.undo", json!({})).unwrap();
    assert!(clip(&s, b.id.0).effect("gaussianBlur").is_none(), "one undo step");
    s.execute("edit.pasteAttributes", json!({"scaleTimes": false, "effects": false})).unwrap();
    let got = clip(&s, b.id.0);
    let kf: Vec<Tick> = got.effect("motion").unwrap().param("scale").unwrap().keyframes.iter().map(|k| k.time).collect();
    assert_eq!(kf, vec![got.source_in, got.source_in + (a_now.source_out() - a_now.source_in)]);
    assert!(got.effect("gaussianBlur").is_none(), "effects unticked");
    assert_eq!(f64_param(&got, "opacity", "opacity"), 0.4);
    // Remove Attributes: Motion back to defaults, effects gone, opacity kept when unticked
    s.execute("edit.pasteAttributes", json!({})).unwrap();
    s.execute("edit.removeAttributes", json!({"opacity": false})).unwrap();
    let got = clip(&s, b.id.0);
    assert_eq!(f64_param(&got, "motion", "rotation"), 0.0);
    assert_eq!(f64_param(&got, "motion", "scale"), 1.0);
    assert!(got.effect("motion").unwrap().param("scale").unwrap().keyframes.is_empty());
    assert_eq!(got.effect("motion").unwrap().param("position").unwrap().value.as_vec2().unwrap(), kition_film_geom::Vec2::new(960.0, 540.0));
    assert!(got.effect("gaussianBlur").is_none());
    assert_eq!(f64_param(&got, "opacity", "opacity"), 0.4);
    // audio: volume pasted onto another audio clip
    let aud = s.active_sequence().unwrap().audio_tracks[0].items.clone();
    s.execute("timeline.select", json!({"clips": [aud[0].id.0]})).unwrap();
    s.execute("effect.setParam", json!({"clip": aud[0].id.0, "effect": "volume", "param": "level", "value": -3.0})).unwrap();
    s.execute("sequence.linkedSelection", json!({"on": false})).unwrap();
    select(&mut s, &[aud[0].id.0]);
    s.execute("edit.copy", json!({})).unwrap();
    select(&mut s, &[aud[3].id.0]);
    s.execute("edit.pasteAttributes", json!({})).unwrap();
    assert_eq!(f64_param(&clip(&s, aud[3].id.0), "volume", "level"), -3.0);
}

/// Two offline files logged before their footage arrives have the default file name in common, and
/// nothing else: each keeps its name, its tape and the clips that play it.
#[test]
fn offline_files_are_not_consolidated() {
    let mut s = demo();
    let shots: Vec<u64> = [("Interview", "A001"), ("Street", "A002")]
        .map(|(name, tape)| {
            s.execute("item.newOfflineFile", json!({"name": name, "tapeName": tape, "description": name})).unwrap()["item"].as_u64().unwrap()
        })
        .to_vec();
    for (index, shot) in shots.iter().enumerate() {
        s.execute("timeline.place", json!({"item": shot, "time": (index as i64 + 100) * 20 * 254_016_000_000})).unwrap();
    }
    let before = s.project.clone();
    assert_eq!(s.execute("edit.consolidateDuplicates", json!({})).unwrap()["removed"], json!([]));
    assert_eq!(s.project, before);
    assert_eq!(s.project.item(ItemId(shots[1])).unwrap().metadata["tapeName"], "A002");
}

#[test]
fn remove_unused_and_consolidate_duplicates() {
    let mut s = demo();
    let n = s.project.items.len();
    let bars = item_named(&s, "Bars and Tone");
    let r = s.execute("edit.removeUnused", json!({})).unwrap();
    let removed: Vec<u64> = r["removed"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    assert!(removed.contains(&bars.0));
    assert_eq!(removed.len(), 3, "bars, leader and colour matte: {r}");
    assert!(s.project.items.values().filter(|i| matches!(i.kind, ItemKind::Sequence(_))).count() == 2, "sequences are kept");
    assert_eq!(s.project.items.len(), n - 3);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.project.items.len(), n);
    // a subclip of an unused clip keeps its parent; removing an unused subclip too
    // duplicates: Duplicate makes a copy of the same media; use it on the timeline then consolidate
    let ocean = item_named(&s, "Ocean_Sunset.mp4");
    s.execute("project.select", json!({"items": [ocean.0]})).unwrap();
    let dup = ItemId(s.execute("edit.duplicate", json!({})).unwrap()["items"][0].as_u64().unwrap());
    s.execute("timeline.place", json!({"item": dup.0, "track": "V3", "audioTrack": "A3", "time": 254016000000_i64})).unwrap();
    let r = s.execute("edit.consolidateDuplicates", json!({})).unwrap();
    assert_eq!(r["removed"], json!([dup.0]));
    assert!(s.project.item(dup).is_none());
    let q = s.active_sequence().unwrap();
    assert!(q.all_tracks().flat_map(|t| t.items.iter()).all(|i| i.item != dup), "clips now use the kept item");
    assert_eq!(q.video_tracks[2].items[0].item, ocean);
    assert_eq!(s.execute("edit.consolidateDuplicates", json!({})).unwrap()["removed"], json!([]));
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.project.item(dup).is_some());
}

#[test]
fn new_sequence_from_clip_bin_from_selection_and_offline_file() {
    let mut s = demo();
    assert!(s.execute("sequence.newFromClip", json!({})).is_err(), "nothing selected in the Project panel");
    let a = item_named(&s, "Desert_Dunes.mp4");
    let b = item_named(&s, "Misty_Forest.mp4");
    s.execute("project.select", json!({"items": [a.0, b.0]})).unwrap();
    let undo0 = s.history.undo.len();
    let r = s.execute("sequence.newFromClip", json!({})).unwrap();
    let seq = ItemId(r["sequence"].as_u64().unwrap());
    assert_eq!(s.state.active_sequence, Some(seq));
    assert_eq!(s.project.item(seq).unwrap().name, "Desert_Dunes.mp4");
    let q = s.project.sequence(seq).unwrap();
    assert_eq!(q.video_tracks[0].items.len(), 2, "both clips, one after the other");
    assert_eq!(q.video_tracks[0].items[1].start, q.video_tracks[0].items[0].end());
    assert_eq!(q.audio_tracks[0].items.len(), 2);
    assert_eq!(s.history.undo.len(), undo0 + 1, "one undo step");
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.project.item(seq).is_none());
    // Bin From Selection
    s.execute("project.select", json!({"items": [a.0, b.0]})).unwrap();
    let r = s.execute("bin.addFromSelection", json!({})).unwrap();
    let bin = kition_film_project::BinId(r["bin"].as_u64().unwrap());
    let found = s.project.root.find_bin(bin).unwrap();
    assert_eq!(found.name, "Bin 01");
    assert_eq!(s.project.root.parent_of(a), Some(bin));
    assert_eq!(s.project.root.parent_of(b), Some(bin));
    // Offline File
    let r = s
        .execute(
            "item.newOfflineFile",
            json!({"fileName": "A001C003.mov", "tapeName": "A001", "timecode": "01:00:00:00", "duration": 1016064000000_i64, "audio": false}),
        )
        .unwrap();
    let it = s.project.item(ItemId(r["item"].as_u64().unwrap())).unwrap();
    let m = it.as_media().unwrap();
    assert!(m.offline && !m.info.has_audio() && m.info.video.is_some());
    assert_eq!(m.info.duration, s.sequence_rate().snap_nearest(Tick(4 * TICKS_PER_SECOND)));
    assert_eq!(m.info.start_timecode, Some(3600 * 24));
    assert_eq!(it.metadata["tapeName"], "A001");
    assert!(s.execute("item.newOfflineFile", json!({"video": false, "audio": false})).is_err());
}

#[test]
fn close_project_and_save_all() {
    let mut s = demo();
    assert!(s.execute("file.saveAll", json!({})).is_err(), "never saved: use Save As");
    let dir = tmp_dir("close-project");
    let path = dir.join("p.kfilm").to_string_lossy().into_owned();
    s.execute("file.saveAs", json!({"path": path})).unwrap();
    s.execute("project.select", json!({"items": [item_named(&s, "Ocean_Sunset.mp4").0]})).unwrap();
    s.execute("edit.label.rose", json!({})).unwrap();
    assert!(s.is_dirty());
    s.execute("file.saveAll", json!({})).unwrap();
    assert!(!s.is_dirty());
    s.execute("edit.label.tan", json!({})).unwrap();
    assert!(s.execute("file.closeProject", json!({})).is_err(), "unsaved changes");
    s.execute("file.closeProject", json!({"force": true})).unwrap();
    assert!(s.project.items.is_empty() && s.path.is_none() && s.state.active_sequence.is_none());
    assert!(!s.history.can_undo());
}

#[test]
fn make_and_edit_subclips() {
    let mut s = demo();
    let ocean = item_named(&s, "Ocean_Sunset.mp4");
    let r24 = kition_media_time::FrameRate::FPS_23_976;
    s.execute("source.open", json!({"id": ocean.0})).unwrap();
    s.execute("project.setMarks", json!({"id": ocean.0, "markIn": r24.tick_of(24).0, "markOut": r24.tick_of(71).0})).unwrap();
    let r = s.execute("clip.makeSubclip", json!({})).unwrap();
    let sub = ItemId(r["item"].as_u64().unwrap());
    let it = s.project.item(sub).unwrap();
    assert_eq!(it.name, "Ocean_Sunset.mp4.Subclip");
    let ItemKind::Subclip { parent, range, restrict_trims } = it.kind.clone() else { panic!() };
    assert_eq!((parent, range.start, range.end(), restrict_trims), (ocean, r24.tick_of(24), r24.tick_of(72), true));
    assert_eq!(s.project.root.parent_of(sub), s.project.root.parent_of(ocean), "made in the parent's bin");
    // edit it in: the clip shows the subclip's media
    s.execute("source.open", json!({"id": sub.0})).unwrap();
    s.execute("playhead.set", json!({"frame": 0})).unwrap();
    let r = s.execute("source.overwrite", json!({})).unwrap();
    let c = clip(&s, r["clips"][0].as_u64().unwrap());
    assert_eq!((c.source_in, c.duration), (r24.tick_of(24), r24.tick_of(48)));
    assert_eq!(crate::media_duration(&s.project, &s.media, sub), Some(r24.tick_of(72)), "trims stop at the subclip's end");
    // Edit Subclip: new range, then no restriction
    s.execute("project.select", json!({"items": [sub.0]})).unwrap();
    s.execute("clip.editSubclip", json!({"startFrame": 10, "endFrame": 20, "restrictTrims": false})).unwrap();
    let ItemKind::Subclip { range, restrict_trims, .. } = s.project.item(sub).unwrap().kind.clone() else { panic!() };
    assert_eq!((range.start, range.end(), restrict_trims), (r24.tick_of(10), r24.tick_of(20), false));
    assert_eq!(crate::media_duration(&s.project, &s.media, sub), crate::media_duration(&s.project, &s.media, ocean));
    assert!(s.execute("clip.editSubclip", json!({"startFrame": 20, "endFrame": 10})).is_err());
    s.execute("clip.editSubclip", json!({"convertToMaster": true})).unwrap();
    assert!(s.project.item(sub).unwrap().as_media().is_some(), "now a master clip of the same media");
    s.execute("edit.undo", json!({})).unwrap();
    assert!(matches!(s.project.item(sub).unwrap().kind, ItemKind::Subclip { .. }));
    // from a timeline clip (nothing in the Source monitor)
    s.state.source_item = None;
    s.state.project_selection.clear();
    let tl = v1(&s)[1].clone();
    select(&mut s, &[tl.id.0]);
    let r = s.execute("clip.makeSubclip", json!({"name": "Shot 2", "restrictTrims": false})).unwrap();
    let ItemKind::Subclip { parent, range, .. } = s.project.item(ItemId(r["item"].as_u64().unwrap())).unwrap().kind.clone() else { panic!() };
    assert_eq!((parent, range.start, range.end()), (tl.item, tl.source_in, tl.source_out()));
}

#[test]
fn modify_audio_channels_and_breakout_to_mono() {
    let mut s = demo();
    let ocean = item_named(&s, "Ocean_Sunset.mp4");
    s.execute("project.select", json!({"items": [ocean.0]})).unwrap();
    let r = s.execute("clip.audioChannels", json!({"format": "mono"})).unwrap();
    assert_eq!(r["items"][0]["clips"], json!([[0], [1]]));
    let map = s.project.item(ocean).unwrap().as_media().unwrap().interpret.audio_channels.clone().unwrap();
    assert_eq!(map.format, AudioChannels::Mono);
    // editing it in makes one mono clip per channel on A1 and A2
    s.execute("sequence.addTracks", json!({"video": 0, "audio": 1})).unwrap();
    let r = s.execute("timeline.place", json!({"item": ocean.0, "track": "V3", "audioTrack": "A3", "time": 10160640000000_i64})).unwrap();
    let ids: Vec<u64> = r["clips"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    let q = s.active_sequence().unwrap();
    let a3 = q.audio_tracks[2].items.iter().find(|i| ids.contains(&i.id.0)).unwrap();
    let a4 = q.audio_tracks[3].items.iter().find(|i| ids.contains(&i.id.0)).unwrap();
    assert_eq!((a3.source_channels.clone(), a4.source_channels.clone()), (vec![0], vec![1]));
    assert_eq!(a3.link, a4.link);
    // bad channel lists are refused; custom map with two channels in one clip
    assert!(s.execute("clip.audioChannels", json!({"format": "stereo", "clips": [[0, 5]]})).is_err());
    s.execute("clip.audioChannels", json!({"format": "stereo", "clips": [[1, 0]]})).unwrap();
    assert_eq!(s.project.item(ocean).unwrap().as_media().unwrap().interpret.audio_channels.as_ref().unwrap().clips, vec![vec![1, 0]]);
    s.execute("clip.audioChannels", json!({"format": "stereo"})).unwrap();
    assert!(s.project.item(ocean).unwrap().as_media().unwrap().interpret.audio_channels.is_none(), "plain stereo is the default");
    // timeline clips: pick the channel a clip plays
    s.state.project_selection.clear();
    let a1 = s.active_sequence().unwrap().audio_tracks[0].items[0].id;
    s.state.selection = vec![a1];
    s.execute("clip.audioChannels", json!({"channels": [1]})).unwrap();
    assert_eq!(clip(&s, a1.0).source_channels, vec![1]);
    // Breakout to Mono
    s.execute("project.select", json!({"items": [ocean.0]})).unwrap();
    let r = s.execute("clip.breakoutToMono", json!({})).unwrap();
    let made: Vec<ItemId> = r["items"].as_array().unwrap().iter().map(|v| ItemId(v.as_u64().unwrap())).collect();
    assert_eq!(made.len(), 2);
    let names: Vec<&str> = made.iter().map(|i| s.project.item(*i).unwrap().name.as_str()).collect();
    assert_eq!(names, ["Ocean_Sunset.mp4 Left", "Ocean_Sunset.mp4 Right"]);
    let right = s.project.item(made[1]).unwrap().as_media().unwrap().interpret.audio_channels.clone().unwrap();
    assert_eq!(right.clips, vec![vec![1]]);
    s.state.project_selection = vec![item_named(&s, "Bars and Tone")];
    s.project = std::sync::Arc::new({
        let mut p = (*s.project).clone();
        if let Some(m) = p.item_mut(item_named(&s, "Bars and Tone")).and_then(|i| i.as_media_mut()) {
            m.info.audio_streams.clear();
        }
        p
    });
    assert!(s.execute("clip.breakoutToMono", json!({})).is_err(), "no audio");
}

/// The command takes the clips it is given as one edit: a second picture that plays with the first moves the later
/// clips no further.
// regressions/issue-speed-of-several-clips
#[test]
fn speed_of_two_clips_that_play_together() {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 2, "audio": 1})).unwrap();
    let matte = s.execute("item.newColorMatte", json!({"color": {"rgb": "#3366CC"}, "duration": 10 * TICKS_PER_SECOND})).unwrap()["item"].clone();
    let second = TICKS_PER_SECOND;
    let mut put = |track: &str, at: i64, long: i64| {
        let placed = s.execute("timeline.place", json!({"item": matte, "track": track, "time": at * second, "duration": long * second})).unwrap();
        placed["clips"][0].as_u64().unwrap()
    };
    let (one, two, later) = (put("V1", 0, 2), put("V2", 0, 2), put("V1", 2, 1));
    let short = put("V2", 4, 1);
    let start = |s: &Session, id: u64| clip(s, id).start.0 / second;
    for clips in [[one, two], [two, one]] {
        s.execute("clip.speedDuration", json!({"clips": clips, "speed": 0.5, "ripple": true})).unwrap();
        assert_eq!((start(&s, later), start(&s, short)), (4, 6));
        s.execute("edit.undo", json!({})).unwrap();
    }
}

/// A list of clips with something else than ids in it changes nothing, whatever is selected.
// regressions/issue-audio-channels-of-a-broken-list
#[test]
fn modify_audio_channels_refuses_a_list_that_is_no_clips() {
    let mut s = demo();
    s.state.project_selection.clear();
    let a1 = s.active_sequence().unwrap().audio_tracks[0].items[0].id;
    s.state.selection = vec![a1];
    let before = s.project.clone();
    for (clips, named) in [(json!([a1.0, null]), "null"), (json!([[0]]), "[0]"), (json!(["A1"]), "\"A1\""), (json!(a1.0), &a1.0.to_string())] {
        let why = s.execute("clip.audioChannels", json!({"clips": clips, "channels": [0]})).unwrap_err().to_string();
        assert!(why.contains(&format!("{named} is none")), "{why}");
        assert_eq!(s.project, before, "{clips}");
    }
    // It is said so before the lock of the selected clip's track is.
    let lock = |s: &mut Session, locked| {
        let sequence = s.state.active_sequence.unwrap();
        std::sync::Arc::make_mut(&mut s.project).sequence_mut(sequence).unwrap().audio_tracks[0].locked = locked;
    };
    lock(&mut s, true);
    let why = s.execute("clip.audioChannels", json!({"clips": [a1.0, null], "channels": [0]})).unwrap_err().to_string();
    assert!(why.contains("null is none"), "{why}");
    lock(&mut s, false);
    s.execute("clip.audioChannels", json!({"clips": null, "channels": [0]})).unwrap();
    assert_eq!(clip(&s, a1.0).source_channels, [0], "without a list, the selected one");
}

#[test]
fn modify_timecode_and_reset() {
    let mut s = demo();
    let ocean = item_named(&s, "Ocean_Sunset.mp4");
    s.execute("project.select", json!({"items": [ocean.0]})).unwrap();
    let r = s.execute("clip.setTimecode", json!({"timecode": "01:00:00:00", "tapeName": "Reel 1"})).unwrap();
    let m = s.project.item(ocean).unwrap();
    let rate = m.as_media().unwrap().frame_rate();
    assert_eq!(r["startTimecode"], 3600 * rate.timecode_base());
    assert_eq!(m.metadata["tapeName"], "Reel 1");
    s.execute("clip.setTimecode", json!({"reset": true})).unwrap();
    assert_eq!(s.project.item(ocean).unwrap().as_media().unwrap().info.start_timecode, None);
    assert!(s.execute("clip.setTimecode", json!({})).is_err());
}

#[test]
fn frame_hold_options_add_frame_hold_and_hold_segment() {
    let mut s = demo();
    let rate = s.sequence_rate();
    let c = v1(&s)[1].clone();
    select(&mut s, &[c.id.0]);
    // Hold on In point
    s.execute("clip.frameHoldOptions", json!({"holdOn": "in"})).unwrap();
    assert_eq!(clip(&s, c.id.0).frame_hold, Some(c.source_in));
    // Out point / playhead / source timecode / sequence time
    s.execute("clip.frameHoldOptions", json!({"holdOn": "out", "holdFilters": true})).unwrap();
    let got = clip(&s, c.id.0);
    assert_eq!(got.frame_hold, Some(rate.snap(c.source_out() - Tick(1))));
    assert!(got.hold_filters);
    s.execute("playhead.set", json!({"time": (c.start + rate.tick_of(10)).0})).unwrap();
    s.execute("clip.frameHoldOptions", json!({"holdOn": "playhead"})).unwrap();
    assert_eq!(clip(&s, c.id.0).frame_hold, Some(rate.snap(c.source_in + rate.tick_of(10))));
    s.execute("clip.frameHoldOptions", json!({"holdOn": "sourceTimecode", "timecode": "00:00:03:00"})).unwrap();
    assert_eq!(clip(&s, c.id.0).frame_hold, Some(rate.tick_of(72)));
    s.execute("clip.frameHoldOptions", json!({"holdOn": "sequenceTime", "time": (c.start + rate.tick_of(5)).0})).unwrap();
    assert_eq!(clip(&s, c.id.0).frame_hold, Some(rate.snap(c.source_in + rate.tick_of(5))));
    assert!(s.execute("clip.frameHoldOptions", json!({"holdOn": "nowhere"})).is_err());
    s.execute("clip.frameHoldOptions", json!({"enabled": false})).unwrap();
    assert_eq!(clip(&s, c.id.0).frame_hold, None);
    // Hold Filters: effects animate through a hold unless it is on
    let mut held = clip(&s, c.id.0);
    held.frame_hold = Some(held.source_in);
    let late = held.start + rate.tick_of(20);
    assert_eq!(held.source_time_at(late), held.source_in);
    assert_eq!(held.effect_time_at(late), held.moving_source_time_at(late));
    held.hold_filters = true;
    assert_eq!(held.effect_time_at(late), held.source_in);

    // Add Frame Hold splits at the playhead and holds the rest of the clip
    let n = v1(&s).len();
    let t = c.start + rate.tick_of(12);
    s.execute("playhead.set", json!({"time": t.0})).unwrap();
    select(&mut s, &[c.id.0]);
    let r = s.execute("clip.frameHold", json!({})).unwrap();
    assert_eq!(v1(&s).len(), n + 1);
    let right = clip(&s, r["clips"][0].as_u64().unwrap());
    assert_eq!((right.start, right.frame_hold), (t, Some(c.source_in + rate.tick_of(12))));
    assert_eq!(clip(&s, c.id.0).frame_hold, None, "the left part plays normally");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v1(&s).len(), n);
    // Insert Frame Hold Segment: a 2 s hold inserted at the playhead, rippling the sequence
    let dur0 = s.active_sequence().unwrap().duration();
    let r = s.execute("clip.insertFrameHoldSegment", json!({})).unwrap();
    let seg = clip(&s, r["clip"].as_u64().unwrap());
    assert_eq!((seg.start, seg.duration, seg.frame_hold), (t, rate.snap_nearest(Tick(2 * TICKS_PER_SECOND)), Some(c.source_in + rate.tick_of(12))));
    assert_eq!(s.active_sequence().unwrap().duration(), dur0 + seg.duration);
    assert_eq!(v1(&s).len(), n + 2, "split + segment");
    s.active_sequence().unwrap().check().unwrap();
    s.execute("playhead.set", json!({"time": 253761984000000_i64})).unwrap();
    s.state.selection.clear();
    assert!(s.execute("clip.insertFrameHoldSegment", json!({})).is_err(), "no clip under the playhead");
}

#[test]
fn field_options_and_time_interpolation_are_stored() {
    let mut s = demo();
    let c = v1(&s)[0].id.0;
    select(&mut s, &[c]);
    s.execute("clip.fieldOptions", json!({"reverseFieldDominance": true, "processing": "flickerRemoval"})).unwrap();
    let fo = clip(&s, c).field_options.unwrap();
    assert!(fo.reverse_field_dominance && fo.processing == FieldProcessing::FlickerRemoval);
    assert!(s.execute("clip.fieldOptions", json!({"processing": "wobble"})).is_err());
    s.execute("clip.timeInterpolation.frameBlending", json!({})).unwrap();
    assert_eq!(clip(&s, c).time_interpolation, TimeInterpolation::FrameBlending);
    s.execute("clip.setTimeInterpolation", json!({"mode": "opticalFlow"})).unwrap();
    assert_eq!(clip(&s, c).time_interpolation, TimeInterpolation::OpticalFlow);
    s.execute("clip.speedDuration", json!({"speed": 0.5, "interpolation": "frameSampling"})).unwrap();
    assert_eq!(clip(&s, c).time_interpolation, TimeInterpolation::FrameSampling);
    // survives a save / load
    let bytes = kdm_model::file::encode(&s.project);
    let back = kdm_model::file::decode(&bytes).unwrap().project;
    let seq = s.state.active_sequence.unwrap();
    assert_eq!(back.sequence(seq).unwrap().find_item(kition_film_project::ClipId(c)).unwrap().1, &clip(&s, c));
}

#[test]
fn inspect_lists_each_clips_time_interpolation() {
    // The web editor's Clip Speed / Duration preselects the clip's interpolation, as upstream's defaults().
    let mut s = demo();
    let c = v1(&s)[0].id.0;
    let at = |s: &Session| {
        let seq = s.state.active_sequence.unwrap();
        let q = s.project.sequence(seq).unwrap();
        let shown = crate::commands::inspect_sequence(s, seq, q);
        shown["video"].as_array().unwrap().iter().flat_map(|t| t["items"].as_array().unwrap().clone()).find(|i| i["clip"] == json!(c)).unwrap()["timeInterpolation"].clone()
    };
    assert_eq!(at(&s), json!("frameSampling"));
    select(&mut s, &[c]);
    s.execute("clip.timeInterpolation.frameBlending", json!({})).unwrap();
    assert_eq!(at(&s), json!("frameBlending"));
}

fn mean_abs_diff(a: &kition_film_render::Image, b: &kition_film_render::Image) -> f32 {
    a.px.iter().zip(&b.px).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.px.len() as f32
}

#[test]
fn frame_blending_renders_in_between_frames() {
    let mut s = demo();
    let c = v1(&s)[2].clone();
    select(&mut s, &[c.id.0]);
    s.execute("sequence.linkedSelection", json!({"on": false})).unwrap();
    select(&mut s, &[c.id.0]);
    s.execute("clip.speedDuration", json!({"speed": 0.5})).unwrap();
    let rate = s.sequence_rate();
    // an odd frame at 50 % lands half-way between two source frames
    let t = c.start + rate.tick_of(31);
    s.execute("playhead.set", json!({"time": t.0})).unwrap();
    let it = clip(&s, c.id.0);
    let src_rate = kition_media_time::FrameRate::FPS_23_976;
    assert!(kition_film_render::interpolation_blend(&it, t, src_rate).is_none(), "frame sampling");
    let sampled = s.render_program(0.125).unwrap();
    s.execute("clip.timeInterpolation.frameBlending", json!({})).unwrap();
    let it = clip(&s, c.id.0);
    let (next, w) = kition_film_render::interpolation_blend(&it, t, src_rate).unwrap();
    assert!((w - 0.5).abs() < 0.01, "half-way: {w}");
    assert_eq!(next, src_rate.tick_of(src_rate.frame_at(it.source_time_at(t)) + 1));
    let blended = s.render_program(0.125).unwrap();
    assert!(mean_abs_diff(&sampled, &blended) > 1e-4, "blending changes the frame");
    // the blend is the average of the two source frames: the next timeline frame samples the later one
    s.execute("clip.timeInterpolation.frameSampling", json!({})).unwrap();
    s.execute("playhead.set", json!({"time": (t + rate.frame_duration()).0})).unwrap();
    let later = s.render_program(0.125).unwrap();
    let mut avg = sampled.clone();
    for (a, b) in avg.px.iter_mut().zip(&later.px) {
        *a = (*a + b) * 0.5;
    }
    assert!(mean_abs_diff(&avg, &blended) < mean_abs_diff(&sampled, &blended), "closer to the average than to either frame");
    // optical flow falls back to blending
    s.execute("clip.timeInterpolation.opticalFlow", json!({})).unwrap();
    s.execute("playhead.set", json!({"time": t.0})).unwrap();
    assert!(mean_abs_diff(&s.render_program(0.125).unwrap(), &blended) < 1e-6);
    // at 100 % nothing is blended
    s.execute("clip.speedDuration", json!({"speed": 1.0})).unwrap();
    assert!(kition_film_render::interpolation_blend(&clip(&s, c.id.0), t, src_rate).is_none());
}

/// A generated picture and an offline file's slate are drawn whole, at the item's own size: a size
/// no sequence may have is refused, and no item is added.
#[test]
fn a_new_items_frame_has_the_limits_of_a_sequences() {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24})).unwrap();
    let commands = [
        "item.newColorMatte",
        "item.newBlackVideo",
        "item.newTransparentVideo",
        "item.newBarsAndTone",
        "item.newCountingLeader",
        "item.newOfflineFile",
    ];
    let before = s.project.items.len();
    for command in commands {
        for (width, height) in [(100_000_u64, 100_000_u64), (32_768, 16_384), (0, 36), (4_294_967_360, 36)] {
            let error = s.execute(command, json!({"width": width, "height": height})).unwrap_err().to_string();
            assert!(error.contains("frame size must be") || error.contains("`width` must be"), "{command} {width}x{height}: {error}");
        }
        assert_eq!(s.project.items.len(), before, "{command}");
    }
    for command in commands {
        let item = ItemId(s.execute(command, json!({"width": 7680, "height": 4320})).unwrap()["item"].as_u64().unwrap());
        assert_eq!(s.project.source_size(item), Some((7680, 4320)), "{command}");
    }
}

/// An offline file without a picture has no frame: its size is neither read from the call or the open
/// sequence nor checked. With a picture the missing side is the sequence's, and the frame has its limits.
#[test]
fn an_offline_sound_has_no_frame_to_check() {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"width": 64, "height": 16_384, "fps": 24})).unwrap();
    let before = s.project.items.len();
    let error = s.execute("item.newOfflineFile", json!({"width": 32_768, "video": true})).unwrap_err().to_string();
    assert!(error.contains("32768x16384") && error.contains("frame size must be"), "{error}");
    assert_eq!(s.project.items.len(), before);
    for size in [json!({"width": 32_768}), json!({"height": 0}), json!({"width": 100_000, "height": 100_000})] {
        let mut params = json!({"video": false});
        params.as_object_mut().unwrap().extend(size.as_object().unwrap().clone());
        let item = ItemId(s.execute("item.newOfflineFile", params).unwrap()["item"].as_u64().unwrap());
        let media = s.project.item(item).and_then(|item| item.as_media()).unwrap();
        assert!(media.info.video.is_none() && media.info.audio_streams.len() == 1, "{size}");
    }
}

#[test]
fn fit_and_fill_frame() {
    let mut s = demo();
    let r = s.execute("item.newColorMatte", json!({"width": 960, "height": 1080, "color": {"rgb": "#FF0000"}})).unwrap();
    let matte = r["item"].as_u64().unwrap();
    let r = s.execute("timeline.place", json!({"item": matte, "track": "V3", "time": 0})).unwrap();
    let c = r["clips"][0].as_u64().unwrap();
    select(&mut s, &[c]);
    s.execute("clip.fillFrame", json!({})).unwrap();
    assert!((f64_param(&clip(&s, c), "motion", "scale") - 2.0).abs() < 1e-11);
    s.execute("clip.fitToFrame", json!({})).unwrap();
    let got = clip(&s, c);
    assert!((f64_param(&got, "motion", "scale") - 1.0).abs() < 1e-11);
    assert_eq!(got.effect("motion").unwrap().param("origin").unwrap().value.as_vec2().unwrap(), kition_film_geom::Vec2::new(480.0, 540.0));
    s.execute("edit.undo", json!({})).unwrap();
    assert!((f64_param(&clip(&s, c), "motion", "scale") - 2.0).abs() < 1e-11);
    s.state.selection.clear();
    assert!(s.execute("clip.fitToFrame", json!({})).is_err());
}

#[test]
fn extract_audio_writes_a_wav_and_imports_it() {
    let mut s = demo();
    let dir = tmp_dir("extract-audio");
    let forest = item_named(&s, "Misty_Forest.mp4");
    s.execute("project.select", json!({"items": [forest.0]})).unwrap();
    // unsaved project, generator media: there is nowhere to put the file
    assert!(s.execute("clip.extractAudio", json!({})).is_err());
    s.execute("file.saveAs", json!({"path": dir.join("x.kfilm").to_string_lossy()})).unwrap();
    let n0 = s.history.undo.len();
    let r = s.execute("clip.extractAudio", json!({})).unwrap();
    let e = &r["extracted"][0];
    let path = e["path"].as_str().unwrap();
    assert!(path.ends_with("Misty_Forest Audio Extracted.wav"), "{path}");
    assert!(std::path::Path::new(path).exists());
    let item = s.project.item(ItemId(e["item"].as_u64().unwrap())).unwrap();
    let m = item.as_media().unwrap();
    assert!(m.info.video.is_none());
    assert_eq!(m.info.audio().unwrap().channels, 2);
    let src_dur = s.project.item(forest).unwrap().duration();
    assert!((m.info.duration - src_dur).0.abs() < TICKS_PER_SECOND / 100, "same length");
    assert_eq!(s.project.root.parent_of(item.id), s.project.root.parent_of(forest));
    assert_eq!(s.history.undo.len(), n0 + 1);
    // again: a new name, not an overwrite
    let r = s.execute("clip.extractAudio", json!({"items": [forest.0]})).unwrap();
    assert!(r["extracted"][0]["path"].as_str().unwrap().ends_with("Audio Extracted 2.wav"));
}

#[test]
fn replace_with_clip_from_source_match_frame_and_bin() {
    let mut s = demo();
    let rate = s.sequence_rate();
    let c = v1(&s)[3].clone();
    let forest = item_named(&s, "Misty_Forest.mp4");
    s.execute("sequence.linkedSelection", json!({"on": false})).unwrap();
    select(&mut s, &[c.id.0]);
    assert!(s.execute("clip.replaceFromSource", json!({})).is_err(), "nothing in the Source monitor");
    s.execute("source.open", json!({"id": forest.0})).unwrap();
    s.execute("project.setMarks", json!({"id": forest.0, "markIn": rate.tick_of(10).0})).unwrap();
    s.execute("clip.replaceFromSource", json!({})).unwrap();
    let got = clip(&s, c.id.0);
    assert_eq!((got.item, got.name.as_str(), got.source_in, got.duration), (forest, "Misty_Forest.mp4", rate.tick_of(10), c.duration));
    assert_eq!(got.effects, c.effects, "effects stay with the timeline clip");
    s.execute("edit.undo", json!({})).unwrap();
    // Match Frame: the Source monitor frame lands on the sequence playhead
    s.execute("playhead.set", json!({"time": (c.start + rate.tick_of(6)).0})).unwrap();
    s.execute("source.setPlayhead", json!({"frame": 50})).unwrap();
    s.execute("clip.replaceFromSourceMatchFrame", json!({})).unwrap();
    let got = clip(&s, c.id.0);
    assert_eq!(got.source_in, rate.tick_of(44));
    assert_eq!(got.source_time_at(c.start + rate.tick_of(6)), rate.tick_of(50));
    s.execute("source.setPlayhead", json!({"frame": 2})).unwrap();
    assert!(s.execute("clip.replaceFromSourceMatchFrame", json!({})).is_err(), "not enough media before the frame");
    // From Bin: the Project panel selection
    let dunes = item_named(&s, "Desert_Dunes.mp4");
    s.execute("project.select", json!({"items": [dunes.0]})).unwrap();
    s.execute("clip.replaceFromBin", json!({})).unwrap();
    assert_eq!((clip(&s, c.id.0).item, clip(&s, c.id.0).source_in), (dunes, Tick::ZERO));
    // an audio-only item can't replace a video clip
    let music = item_named(&s, "Ambient_Score.wav");
    assert!(s.execute("clip.replaceFromBin", json!({"item": music.0})).is_err());
}

#[test]
fn replace_match_frame_on_a_reversed_clip() {
    // The demo clip spans 119 frames. At 2x it ends halfway through frame 59,
    // so frame 57 is five source frames from the boundary. Reverse playback
    // samples the tick just before it: source frame 4, or 7 with an In of 3.
    for (speed, elapsed, source_frame, first) in [(1, 118, 0, 0), (2, 57, 7, 3)] {
        let mut s = demo();
        let rate = s.sequence_rate();
        let id = v1(&s)[3].id.0;
        let forest = item_named(&s, "Misty_Forest.mp4");
        s.execute("sequence.linkedSelection", json!({"on": false})).unwrap();
        select(&mut s, &[id]);
        s.execute("clip.speedDuration", json!({"speed": speed, "reverse": true})).unwrap();
        if speed == 2 {
            s.execute("clip.frameHoldOptions", json!({"holdOn": "in"})).unwrap();
        }
        let before = clip(&s, id);
        let ph = before.start + rate.tick_of(elapsed);
        s.execute("playhead.set", json!({"time": ph.0})).unwrap();
        assert_eq!(s.playhead(), ph);
        s.execute("source.open", json!({"id": forest.0})).unwrap();
        s.execute("source.setPlayhead", json!({"frame": source_frame})).unwrap();
        let result = s.execute("clip.replaceFromSourceMatchFrame", json!({}));
        assert!(result.is_ok(), "a reversed clip must match near its end: {result:?}");
        let got = clip(&s, id);
        assert_eq!((got.item, got.range(), got.source_in), (forest, before.range(), rate.tick_of(first)));
        assert!(got.reverse && got.frame_hold.is_none());
        assert_eq!(rate.frame_at(got.source_time_at(ph)), source_frame);

        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(clip(&s, id), before);
        s.execute("playhead.set", json!({"time": before.start.0})).unwrap();
        s.execute("source.setPlayhead", json!({"frame": 0})).unwrap();
        assert!(s.execute("clip.replaceFromSourceMatchFrame", json!({})).is_err());
        assert_eq!(clip(&s, id), before);
    }
}

#[test]
fn match_frame_respects_a_restricted_subclip_in() {
    for reverse in [true, false] {
        let mut s = demo();
        let rate = s.sequence_rate();
        let id = v1(&s)[3].id.0;
        let forest = item_named(&s, "Misty_Forest.mp4");
        s.execute("sequence.linkedSelection", json!({"on": false})).unwrap();
        select(&mut s, &[id]);
        s.execute("clip.speedDuration", json!({"speed": 1, "reverse": reverse})).unwrap();
        let before = clip(&s, id);
        let ph = if reverse { before.end() - rate.tick_of(2) } else { before.start + rate.tick_of(1) };
        s.execute("playhead.set", json!({"time": ph.0})).unwrap();

        for restricted in [true, false] {
            let params = json!({"id": forest.0, "start": rate.tick_of(10).0, "end": rate.tick_of(160).0, "restrictTrims": restricted});
            let sub = s.execute("clip.makeSubclip", params).unwrap()["item"].clone();
            s.execute("source.open", json!({"id": sub})).unwrap();
            select(&mut s, &[id]);
            s.execute("source.setPlayhead", json!({"frame": 10})).unwrap();
            if restricted {
                // Matching frame 10 would need frame 9, outside the permitted range.
                let result = s.execute("clip.replaceFromSourceMatchFrame", json!({}));
                assert!(result.is_err(), "Match Frame borrowed media before the subclip In");
                assert_eq!(clip(&s, id), before);
                s.execute("source.setPlayhead", json!({"frame": 11})).unwrap();
            }
            s.execute("clip.replaceFromSourceMatchFrame", json!({})).unwrap();
            let got = clip(&s, id);
            assert_eq!(got.source_in, rate.tick_of(if restricted { 10 } else { 9 }));
            assert_eq!(rate.frame_at(got.source_time_at(ph)), if restricted { 11 } else { 10 });
            s.execute("edit.undo", json!({})).unwrap();
            assert_eq!(clip(&s, id), before);
        }
    }
}

/// A split edit reversed over media of another frame rate: picture and sound match one moment, not a
/// source frame each.
#[test]
fn match_frame_moves_a_reversed_picture_and_its_sound_together() {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24_000.0 / 1001.0, "video": 1, "audio": 1})).unwrap();
    let source_rate = s.sequence_rate();
    let film = s.execute("item.newBarsAndTone", json!({"duration": source_rate.tick_of(240).0})).unwrap()["item"].clone();
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 30_000.0 / 1001.0, "video": 1, "audio": 1})).unwrap();
    let rate = s.sequence_rate();
    let old = s.execute("item.newBarsAndTone", json!({"duration": rate.tick_of(240).0})).unwrap()["item"].clone();
    let params = json!({"item": old, "frame": 24, "sourceIn": rate.tick_of(48).0, "duration": rate.tick_of(24).0});
    let clips = s.execute("timeline.place", params).unwrap()["clips"].clone();
    s.execute("sequence.linkedSelection", json!({"on": false})).unwrap();
    s.execute("timeline.trim", json!({"clip": clips[1], "edge": "out", "delta": rate.tick_of(-3).0})).unwrap();
    s.execute("sequence.linkedSelection", json!({"on": true})).unwrap();
    s.execute("timeline.select", json!({"clips": clips})).unwrap();
    s.execute("clip.speedDuration", json!({"speed": 1, "reverse": true})).unwrap();
    let ph = rate.tick_of(30);
    s.execute("playhead.set", json!({"time": ph.0})).unwrap();
    s.execute("source.open", json!({"id": film})).unwrap();
    s.execute("source.setPlayhead", json!({"frame": 100})).unwrap();
    s.execute("clip.replaceFromSourceMatchFrame", json!({})).unwrap();
    let [video, audio] = [0, 1].map(|n| clip(&s, clips[n].as_u64().unwrap()));
    assert!(video.reverse && audio.reverse && audio.duration < video.duration, "{video:?} {audio:?}");
    assert_eq!(source_rate.frame_at(video.source_time_at(ph)), 100, "the picture shows the matched frame");
    assert_eq!(audio.source_time_at(ph), video.source_time_at(ph), "the sound left the picture");
}

#[test]
fn match_frame_respects_a_restricted_subclip_out() {
    for reverse in [false, true] {
        let mut s = demo();
        let rate = s.sequence_rate();
        let id = v1(&s)[3].id.0;
        let forest = item_named(&s, "Misty_Forest.mp4");
        s.execute("sequence.linkedSelection", json!({"on": false})).unwrap();
        select(&mut s, &[id]);
        s.execute("clip.speedDuration", json!({"speed": 1, "reverse": reverse})).unwrap();
        let before = clip(&s, id);
        let frames = rate.frame_at(before.duration);
        // The subclip is as long as the clip: at the clip's second frame only its own second fits (its
        // last but one, reversed).
        s.execute("playhead.set", json!({"time": (before.start + rate.tick_of(1)).0})).unwrap();
        let second = if reverse { 10 + frames - 2 } else { 11 };
        for restricted in [true, false] {
            let params = json!({"id": forest.0, "startFrame": 10, "endFrame": 10 + frames, "restrictTrims": restricted});
            let sub = s.execute("clip.makeSubclip", params).unwrap()["item"].clone();
            s.execute("source.open", json!({"id": sub})).unwrap();
            select(&mut s, &[id]);
            s.execute("source.setPlayhead", json!({"frame": second + 1})).unwrap();
            let result = s.execute("clip.replaceFromSourceMatchFrame", json!({}));
            assert_eq!(result.is_err(), restricted, "one frame after the subclip Out (reversed: {reverse}): {result:?}");
            if restricted {
                assert_eq!(clip(&s, id), before);
                s.execute("source.setPlayhead", json!({"frame": second})).unwrap();
                s.execute("clip.replaceFromSourceMatchFrame", json!({})).unwrap();
                assert_eq!(clip(&s, id).source_in, rate.tick_of(10));
            }
            s.execute("edit.undo", json!({})).unwrap();
            assert_eq!(clip(&s, id), before);
        }
    }
}

/// A held clip can be made longer than its media. Released, it plays again from inside it.
#[test]
fn a_released_hold_plays_from_inside_its_media() {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 1, "audio": 0})).unwrap();
    let rate = s.sequence_rate();
    let matte = s.execute("item.newColorMatte", json!({"duration": rate.tick_of(96).0})).unwrap()["item"].clone();
    let subclip = |s: &mut Session, end: i64| {
        let params = json!({"id": matte, "startFrame": 10, "endFrame": end, "restrictTrims": true});
        s.execute("clip.makeSubclip", params).unwrap()["item"].clone()
    };
    let (long, short) = (subclip(&mut s, 90), subclip(&mut s, 30));
    for (item, first, at) in [(matte, 0, 24), (long, 10, 84), (short, 10, 144)] {
        let params = json!({"item": item, "track": "V1", "frame": at, "duration": rate.tick_of(20).0});
        let id = s.execute("timeline.place", params).unwrap()["clips"][0].as_u64().unwrap();
        select(&mut s, &[id]);
        s.execute("clip.frameHoldOptions", json!({"holdOn": "in"})).unwrap();
        s.execute("timeline.trim", json!({"clip": id, "edge": "in", "delta": rate.tick_of(-6).0})).unwrap();
        let held = clip(&s, id);
        assert_eq!((held.start, held.source_in, held.frame_hold), (rate.tick_of(at - 6), rate.tick_of(first - 6), Some(rate.tick_of(first))));
        // the file keeps it as it is
        let mut reopened = Session::default();
        reopened.open_snapshot(&s.snapshot().unwrap()).unwrap();
        assert!(reopened.project.items == s.project.items, "the held clip changed in the file");
        s.execute("clip.frameHoldOptions", json!({"enabled": false})).unwrap();
        let released = clip(&s, id);
        assert_eq!((released.range(), released.source_in, released.frame_hold), (held.range(), rate.tick_of(first), None));
    }
}

/// Replace With Clip ▸ From Bin restarts the clip at the new item's In point;
/// `keepSourceIn` keeps the clip's place in the media instead.
#[test]
fn replace_from_bin_keeps_the_source_in_on_request() {
    let mut s = demo();
    let rate = s.sequence_rate();
    s.execute("sequence.linkedSelection", json!({"on": false})).unwrap();
    let c = v1(&s)[3].clone();
    let dunes = item_named(&s, "Desert_Dunes.mp4");
    let forest = item_named(&s, "Misty_Forest.mp4");
    // disabled without a clip and a replacement, with or without the new parameter
    s.execute("timeline.select", json!({"clips": []})).unwrap();
    assert!(matches!(s.execute("clip.replaceFromBin", json!({"keepSourceIn": true})), Err(crate::EngineError::Disabled(..))));
    // give the clip a source In that is not the start of its media
    s.execute("timeline.trim", json!({"clip": c.id.0, "edge": "in", "mode": "regular", "delta": s.sequence_rate().tick_of(7).0})).unwrap();
    let trimmed = clip(&s, c.id.0);
    assert_eq!(trimmed.source_in, c.source_in + rate.tick_of(7));
    select(&mut s, &[c.id.0]);
    s.execute("project.select", json!({"items": [dunes.0]})).unwrap();
    let before = s.project.clone();
    // default: the replacement starts at the item's In point, and the result is what it was
    let r = s.execute("clip.replaceFromBin", json!({})).unwrap();
    assert_eq!((clip(&s, c.id.0).item, clip(&s, c.id.0).source_in), (dunes, Tick::ZERO));
    assert_eq!(r, json!({"clips": [c.id.0], "item": dunes.0, "short": []}));
    s.execute("edit.undo", json!({})).unwrap();
    // `next_id` can differ across the KDM state round trip (see `ignoring_next_id`); everything
    // else must come back exactly.
    assert_eq!(crate::ignoring_next_id((*s.project).clone(), &before), *before);
    // keepSourceIn: the same place in the new media, everything else as before
    let r = s.execute("clip.replaceFromBin", json!({"keepSourceIn": true})).unwrap();
    let got = clip(&s, c.id.0);
    assert_eq!((got.item, got.source_in, got.start, got.duration), (dunes, trimmed.source_in, trimmed.start, trimmed.duration));
    assert_eq!(r, json!({"clips": [c.id.0], "item": dunes.0, "short": [], "sourceInClamped": []}));
    let after = s.project.clone();
    s.execute("edit.undo", json!({})).unwrap();
    // `next_id` can differ across the KDM state round trip (see `crate::ignoring_next_id`);
    // everything else must come back exactly.
    assert_eq!(crate::ignoring_next_id((*s.project).clone(), &before), *before);
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(crate::ignoring_next_id((*s.project).clone(), &after), *after);
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("clip.replaceFromBin", json!({"keepSourceIn": false})).unwrap();
    assert_eq!(clip(&s, c.id.0).source_in, Tick::ZERO);
    s.execute("edit.undo", json!({})).unwrap();

    // a subclip that restricts trims has no media outside its range: a kept In before or after it
    // moves to its first or last frame, and the result names the clip
    let sub = |s: &mut Session, from: Tick, to: Tick, restrict: bool| {
        let r = s.execute("clip.makeSubclip", json!({"id": forest.0, "start": from.0, "end": to.0, "restrictTrims": restrict})).unwrap();
        ItemId(r["item"].as_u64().unwrap())
    };
    let kept = trimmed.source_in;
    let media_frame = s.project.item(forest).unwrap().as_media().unwrap().frame_rate().frame_duration();
    assert!(kept > rate.tick_of(10) && media_frame > Tick::ZERO);
    let later = sub(&mut s, kept + rate.tick_of(3), kept + rate.tick_of(15), true);
    let earlier = sub(&mut s, Tick::ZERO, kept - rate.tick_of(2), true);
    let loose = sub(&mut s, kept + rate.tick_of(3), kept + rate.tick_of(15), false);
    for (item, want, clamped) in [(later, kept + rate.tick_of(3), true), (earlier, kept - rate.tick_of(2) - media_frame, true), (loose, kept, false)]
    {
        let r = s.execute("clip.replaceFromBin", json!({"item": item.0, "keepSourceIn": true})).unwrap();
        let got = clip(&s, c.id.0);
        assert_eq!((got.item, got.source_in, got.start, got.duration), (item, want, trimmed.start, trimmed.duration));
        assert_eq!(r["sourceInClamped"], if clamped { json!([c.id.0]) } else { json!([]) });
        s.execute("edit.undo", json!({})).unwrap();
    }
    // a kept In that is already inside the subclip stays where it is
    let around = sub(&mut s, kept - rate.tick_of(5), kept + rate.tick_of(23), true);
    let r = s.execute("clip.replaceFromBin", json!({"item": around.0, "keepSourceIn": true})).unwrap();
    assert_eq!((clip(&s, c.id.0).source_in, &r["sourceInClamped"]), (kept, &json!([])));
    // hostile values of the flag fall back to the default
    s.execute("edit.undo", json!({})).unwrap();
    for junk in [json!("yes"), json!(1), json!(null), json!([true])] {
        let r = s.execute("clip.replaceFromBin", json!({"item": dunes.0, "keepSourceIn": junk})).unwrap();
        assert_eq!((clip(&s, c.id.0).source_in, r.get("sourceInClamped")), (Tick::ZERO, None));
        s.execute("edit.undo", json!({})).unwrap();
    }
}

/// A replacement shorter than the clip's slot left the clip running past the end of its media
/// without a word. The three Replace With Clip commands now say which clips are short, by how
/// many sequence frames.
#[test]
fn replace_with_clip_reports_clips_that_run_past_the_new_media() {
    let mut s = demo();
    let rate = s.sequence_rate();
    let demo_seq = s.state.active_sequence.unwrap();
    s.execute("sequence.linkedSelection", json!({"on": false})).unwrap();
    let c = v1(&s)[3].clone();
    let slot = rate.frame_at(c.duration);
    let forest = item_named(&s, "Misty_Forest.mp4");
    let forest_len = s.project.item(forest).unwrap().as_media().unwrap().info.duration;
    assert!(slot > 12 && forest_len > c.duration + rate.tick_of(40), "the clip is longer than 12 frames and shorter than the media");
    let state = |s: &Session| {
        let it = clip(s, c.id.0);
        (it.item, it.source_in, it.start, it.duration)
    };
    select(&mut s, &[c.id.0]);

    // From Bin, with 12 frames of media (a subclip that restricts trims): the edit is what it
    // always was, and the result says the clip is short
    let r = s.execute("clip.makeSubclip", json!({"id": forest.0, "start": rate.tick_of(10).0, "end": rate.tick_of(22).0})).unwrap();
    let short = ItemId(r["item"].as_u64().unwrap());
    let before = s.project.clone();
    let r = s.execute("clip.replaceFromBin", json!({"item": short.0})).unwrap();
    assert_eq!(state(&s), (short, rate.tick_of(10), c.start, c.duration), "the edit itself is not changed");
    assert_eq!(r["short"], json!([{"clip": c.id.0, "shortBy": rate.tick_of(slot - 12).0}]));
    let after = s.project.clone();
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(crate::ignoring_next_id((*s.project).clone(), &before), *before);
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(crate::ignoring_next_id((*s.project).clone(), &after), *after);
    s.execute("edit.undo", json!({})).unwrap();
    // long enough media: nothing is short
    assert_eq!(s.execute("clip.replaceFromBin", json!({"item": forest.0})).unwrap()["short"], json!([]));
    s.execute("edit.undo", json!({})).unwrap();

    // From Source Monitor, with the Source In 20 frames before the end of the media
    let frames = |t: Tick| (t.0 + rate.frame_duration().0 - 1) / rate.frame_duration().0;
    s.execute("source.open", json!({"id": forest.0})).unwrap();
    let mark = forest_len - rate.tick_of(20);
    s.execute("project.setMarks", json!({"id": forest.0, "markIn": mark.0})).unwrap();
    let r = s.execute("clip.replaceFromSource", json!({})).unwrap();
    let got = clip(&s, c.id.0);
    assert_eq!(r["short"], json!([{"clip": c.id.0, "shortBy": rate.tick_of(frames(got.source_out() - forest_len)).0}]));
    assert_eq!(frames(got.source_out() - forest_len), slot - 20);
    s.execute("edit.undo", json!({})).unwrap();
    // Match Frame: the last frame of the media on the clip's first frame
    s.execute("playhead.set", json!({"time": c.start.0})).unwrap();
    s.execute("source.setPlayhead", json!({"time": (forest_len - rate.tick_of(1)).0})).unwrap();
    let r = s.execute("clip.replaceFromSourceMatchFrame", json!({})).unwrap();
    assert_eq!(r["short"], json!([{"clip": c.id.0, "shortBy": rate.tick_of(slot - 1).0}]));
    s.execute("edit.undo", json!({})).unwrap();
    // with enough media after the frame, nothing is short
    s.execute("source.setPlayhead", json!({"frame": 5})).unwrap();
    assert_eq!(s.execute("clip.replaceFromSourceMatchFrame", json!({})).unwrap()["short"], json!([]));
    s.execute("edit.undo", json!({})).unwrap();

    // never more than the clip itself: an In that lies past the end of the new media altogether
    s.execute("timeline.trim", json!({"clip": c.id.0, "edge": "in", "mode": "regular", "delta": s.sequence_rate().tick_of(7).0})).unwrap();
    let trimmed = clip(&s, c.id.0);
    s.execute("sequence.new", json!({"name": "Brief"})).unwrap();
    let brief = s.state.active_sequence.unwrap();
    s.execute("timeline.place", json!({"item": forest.0, "time": 0})).unwrap();
    let placed = s.active_sequence().unwrap().video_tracks[0].items[0].clone();
    s.execute("timeline.trim", json!({"clip": placed.id.0, "edge": "out", "mode": "regular", "delta": (rate.tick_of(3) - placed.duration).0}))
        .unwrap();
    s.execute("sequence.open", json!({"id": demo_seq.0})).unwrap();
    select(&mut s, &[c.id.0]);
    assert!(trimmed.source_in > s.project.sequence(brief).unwrap().duration(), "the kept In is past the end of the nested sequence");
    let r = s.execute("clip.replaceFromBin", json!({"clips": [c.id.0], "item": brief.0, "keepSourceIn": true})).unwrap();
    assert_eq!(clip(&s, c.id.0).source_in, trimmed.source_in);
    assert_eq!(r["short"], json!([{"clip": c.id.0, "shortBy": rate.tick_of(rate.frame_at(trimmed.duration)).0}]), "all of the clip, not more");
}

#[test]
fn audio_source_channels_pick_what_a_clip_plays() {
    let mut it = v1(&demo())[0].clone();
    assert_eq!(kition_film_render::audio::source_pair(&it, 2), (0, 1));
    assert_eq!(kition_film_render::audio::source_pair(&it, 1), (0, 0));
    it.source_channels = vec![1];
    assert_eq!(kition_film_render::audio::source_pair(&it, 2), (1, 1));
    it.source_channels = vec![1, 0];
    assert_eq!(kition_film_render::audio::source_pair(&it, 2), (1, 0));
    it.source_channels = vec![5];
    assert_eq!(kition_film_render::audio::source_pair(&it, 2), (0, 0), "missing channels fall back to the first");
}

#[test]
fn subclip_source_monitor_trims_and_markers() {
    let mut s = demo();
    let ocean = item_named(&s, "Ocean_Sunset.mp4");
    let r24 = kition_media_time::FrameRate::FPS_23_976;
    let f = |n: i64| r24.tick_of(n);
    // clip markers on the master clip at frames 10, 30, 60 and 90
    let mut p = (*s.project).clone();
    if let Some(ItemKind::Media(m)) = p.item_mut(ocean).map(|i| &mut i.kind) {
        for (k, n) in [10, 30, 60, 90].into_iter().enumerate() {
            m.markers.push(kition_film_project::Marker {
                id: kition_film_project::MarkerId(9000 + k as u64),
                start: f(n),
                duration: Tick::ZERO,
                name: format!("m{n}"),
                comment: String::new(),
                kind: kition_film_project::MarkerKind::Comment,
                color: Label::Green,
            });
        }
    }
    s.project = std::sync::Arc::new(p);
    s.execute("project.setMarks", json!({"id": ocean.0, "markIn": f(24).0, "markOut": f(71).0})).unwrap();
    s.execute("project.select", json!({"items": [ocean.0]})).unwrap();
    s.state.source_item = None;
    let sub = ItemId(s.execute("clip.makeSubclip", json!({})).unwrap()["item"].as_u64().unwrap());
    // the Source monitor shows the subclip's range, opens at its In and keeps the playhead inside
    s.execute("source.open", json!({"id": sub.0})).unwrap();
    let v = s.execute("source.inspect", json!({})).unwrap();
    assert_eq!((v["start"].as_i64(), v["end"].as_i64(), v["playhead"].as_i64()), (Some(f(24).0), Some(f(72).0), Some(f(24).0)));
    assert_eq!(v["media"], ocean.0);
    // inherited markers: the master clip's markers inside the range
    let names: Vec<&str> = v["markers"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["m30", "m60"]);
    assert_eq!(s.execute("source.setPlayhead", json!({"frame": 0})).unwrap()["time"], f(24).0);
    assert_eq!(s.execute("source.setPlayhead", json!({"frame": 500})).unwrap()["time"], f(71).0);
    // edited in on V3 at 100 s: In 24, 48 frames
    let r = s.execute("timeline.place", json!({"item": sub.0, "track": "V3", "time": 25401600000000_i64})).unwrap();
    let c = r["clips"][0].as_u64().unwrap();
    let start = clip(&s, c).start;
    assert_eq!((clip(&s, c).source_in, clip(&s, c).duration), (f(24), f(48)));
    // restricted trims: no handles beyond the subclip on either side
    let trim = |s: &mut Session, edge: &str, d: i64| {
        s.execute("timeline.trim", json!({"clip": c, "edge": edge, "delta": s.sequence_rate().tick_of(d).0})).unwrap();
        let it = clip(s, c);
        (r24.frame_at(it.start - start), r24.frame_at(it.source_in), r24.frame_at(it.duration))
    };
    assert_eq!(trim(&mut s, "in", -10), (0, 24, 48), "head stops at the subclip's In");
    assert_eq!(trim(&mut s, "out", 10), (0, 24, 48), "tail stops at the subclip's Out");
    assert_eq!(trim(&mut s, "in", 6), (6, 30, 42));
    assert_eq!(trim(&mut s, "in", -10), (0, 24, 48), "only back to the subclip's In");
    // slip stays inside the subclip too
    trim(&mut s, "out", -8);
    s.execute("timeline.slip", json!({"clip": c, "delta": s.sequence_rate().tick_of(-20).0})).unwrap();
    assert_eq!(r24.frame_at(clip(&s, c).source_in), 24);
    s.execute("timeline.slip", json!({"clip": c, "delta": s.sequence_rate().tick_of(20).0})).unwrap();
    assert_eq!(r24.frame_at(clip(&s, c).source_in), 32, "In + 40 frames used = the subclip's Out");
    // without the restriction the master clip's media is the limit (and the monitor shows it all,
    // with the subclip's range as In / Out)
    s.execute("project.select", json!({"items": [sub.0]})).unwrap();
    s.execute("clip.editSubclip", json!({"restrictTrims": false})).unwrap();
    s.execute("timeline.slip", json!({"clip": c, "delta": s.sequence_rate().tick_of(-20).0})).unwrap();
    assert_eq!(r24.frame_at(clip(&s, c).source_in), 12);
    let v = s.execute("source.inspect", json!({})).unwrap();
    assert_eq!((v["start"].as_i64(), v["markIn"].as_i64(), v["markOut"].as_i64()), (Some(0), Some(f(24).0), Some(f(71).0)));
    assert_eq!(v["subclip"]["restrictTrims"], false);
    // Convert to Master Clip: the whole media, marked with the range, keeping the inherited markers
    s.execute("clip.editSubclip", json!({"convertToMaster": true})).unwrap();
    let m = s.project.item(sub).unwrap().as_media().unwrap().clone();
    assert_eq!((m.mark_in, m.mark_out), (Some(f(24)), Some(f(71))));
    assert_eq!(m.markers.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(), ["m30", "m60"]);
    s.execute("edit.undo", json!({})).unwrap();
    assert!(matches!(s.project.item(sub).unwrap().kind, ItemKind::Subclip { restrict_trims: false, .. }));
}

/// A Color Matte's color can be changed after it is created; the generated frames follow,
/// and undo brings the old color back (the media pool regenerates the matte, it doesn't keep
/// serving the first one).
#[test]
fn color_matte_color_changes_and_undoes() {
    let mut s = demo();
    let matte = s.execute("item.newColorMatte", json!({"width": 64, "height": 36, "color": {"rgb": "#FF0000"}})).unwrap()["item"].as_u64().unwrap();
    let px = |s: &Session| {
        let f = s.source(ItemId(matte)).unwrap().video_frame(kition_media_source::FrameRequest::full(Tick::ZERO)).unwrap();
        f.to_rgba8()[..3].to_vec()
    };
    assert_eq!(px(&s), [255, 0, 0]);
    let r = s.execute("project.matteColor", json!({"id": matte, "color": {"rgb": "#0000FF"}})).unwrap();
    assert_eq!(r["color"], json!({"rgb": "#0000FF"}));
    assert_eq!(px(&s), [0, 0, 255]);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(px(&s), [255, 0, 0]);
    // the selected matte when no item is named; anything else is refused
    s.state.project_selection = vec![ItemId(matte)];
    s.execute("project.matteColor", json!({"color": {"rgb": "#00FF00"}})).unwrap();
    assert_eq!(px(&s), [0, 255, 0]);
    let bars = s.execute("item.newBarsAndTone", json!({})).unwrap()["item"].as_u64().unwrap();
    assert!(s.execute("project.matteColor", json!({"id": bars, "color": {"rgb": "#00FF00"}})).is_err());
    assert!(s.execute("project.matteColor", json!({"id": matte, "color": "green"})).is_err());
}

/// A damaged project whose subclip is its own parent: `media_duration` followed the chain
/// without a bound and overflowed the stack. It gives up after a few hops now.
#[test]
fn a_cyclic_subclip_chain_has_no_media_duration() {
    let mut s = demo();
    let ocean = item_named(&s, "Ocean_Sunset.mp4");
    s.execute("source.open", json!({"id": ocean.0})).unwrap();
    let sub = ItemId(s.execute("clip.makeSubclip", json!({})).unwrap()["item"].as_u64().unwrap());
    s.execute("clip.editSubclip", json!({"id": sub.0, "restrictTrims": false})).unwrap();
    let Some(ItemKind::Subclip { parent, .. }) = std::sync::Arc::make_mut(&mut s.project).item_mut(sub).map(|i| &mut i.kind) else { panic!() };
    *parent = sub;
    assert_eq!(crate::media_duration(&s.project, &s.media, sub), None);
}

/// Add Edit with a clip selected cut every targeted track. It now cuts only
/// the selected clips under the playhead; with nothing selected there, the targeted tracks.
#[test]
fn add_edit_cuts_only_the_selected_clips() {
    let mut s = demo();
    let count = |s: &Session| {
        let q = s.active_sequence().unwrap();
        (q.video_tracks.iter().map(|t| t.items.len()).sum::<usize>(), q.audio_tracks.iter().map(|t| t.items.len()).sum::<usize>())
    };
    // a V1 clip and a time inside it
    let first = v1(&s)[1].clone();
    let t = first.start + kition_media_time::Tick(first.duration.0 / 2);
    let (v0, a0) = count(&s);
    s.state.selection = vec![first.id];
    s.execute("sequence.addEdit", json!({"time": t.0})).unwrap();
    let (v1n, a1n) = count(&s);
    assert_eq!((v1n, a1n), (v0 + 1, a0), "only the selected V1 clip is cut");
    // nothing selected under the playhead: every targeted track is cut
    s.execute("edit.undo", json!({})).unwrap();
    s.state.selection.clear();
    let r = s.execute("sequence.addEdit", json!({"time": t.0})).unwrap();
    assert!(r["cuts"].as_u64().unwrap() > 1, "{r}");
}

/// The Source monitor draws its picture at the clip's own size and offers the Drag Video Only /
/// Drag Audio Only buttons by the streams the clip's media has (upstream `monitor.rs` `show`,
/// `source_drag.rs`): `source.inspect` says both, for the media a subclip resolves to.
#[test]
fn source_inspect_names_the_media_size_and_streams() {
    let mut s = demo();
    let matte = s.execute("item.newColorMatte", json!({"width": 64, "height": 36, "color": {"rgb": "#FF0000"}})).unwrap()["item"].as_u64().unwrap();
    s.execute("source.open", json!({"id": matte})).unwrap();
    let v = s.execute("source.inspect", json!({})).unwrap();
    assert_eq!((v["width"].as_u64(), v["height"].as_u64()), (Some(64), Some(36)));
    assert_eq!((v["hasVideo"].as_bool(), v["hasAudio"].as_bool()), (Some(true), Some(false)));
    let bars = item_named(&s, "Bars and Tone");
    s.execute("source.open", json!({"id": bars.0})).unwrap();
    let v = s.execute("source.inspect", json!({})).unwrap();
    assert_eq!((v["hasVideo"].as_bool(), v["hasAudio"].as_bool()), (Some(true), Some(true)));
    assert!(v["width"].as_u64().unwrap_or(0) > 0 && v["height"].as_u64().unwrap_or(0) > 0, "{v}");
    let sequence = s.state.active_sequence.unwrap();
    s.execute("source.open", json!({"id": sequence.0})).unwrap();
    let v = s.execute("source.inspect", json!({})).unwrap();
    let settings = s.project.sequence(sequence).unwrap().settings.clone();
    assert_eq!((v["width"].as_u64(), v["height"].as_u64()), (Some(u64::from(settings.width)), Some(u64::from(settings.height))));
    assert_eq!(v["hasVideo"].as_bool(), Some(true));
    // A sound-only clip has no picture.
    let music = item_named(&s, "Ambient_Score.wav");
    s.execute("source.open", json!({"id": music.0})).unwrap();
    let v = s.execute("source.inspect", json!({})).unwrap();
    assert_eq!((v["width"].as_u64(), v["height"].as_u64()), (Some(0), Some(0)));
    assert_eq!((v["hasVideo"].as_bool(), v["hasAudio"].as_bool()), (Some(false), Some(true)));
    // A subclip shows its parent's picture and streams (the subclip item itself reports no sound).
    let r24 = kition_media_time::FrameRate::FPS_23_976;
    s.execute("project.setMarks", json!({"id": bars.0, "markIn": r24.tick_of(24).0, "markOut": r24.tick_of(71).0})).unwrap();
    s.execute("project.select", json!({"items": [bars.0]})).unwrap();
    s.state.source_item = None;
    let sub = ItemId(s.execute("clip.makeSubclip", json!({})).unwrap()["item"].as_u64().unwrap());
    s.execute("source.open", json!({"id": sub.0})).unwrap();
    let v = s.execute("source.inspect", json!({})).unwrap();
    assert_eq!(v["media"], bars.0);
    let parent = s.project.item(bars).unwrap().as_media().unwrap().info.video.clone().unwrap();
    assert_eq!((v["width"].as_u64(), v["height"].as_u64()), (Some(u64::from(parent.width)), Some(u64::from(parent.height))));
    assert_eq!((v["hasVideo"].as_bool(), v["hasAudio"].as_bool()), (Some(true), Some(true)));
}

/// The Source monitor colours its markers by their label, as upstream's `mini_timeline` does
/// (`marker_rgb`): `source.inspect` names each marker's colour.
#[test]
fn source_inspect_names_marker_colours() {
    let mut s = demo();
    let bars = item_named(&s, "Bars and Tone");
    s.execute("source.open", json!({"id": bars.0})).unwrap();
    s.execute("source.setPlayhead", json!({"frame": 12})).unwrap();
    s.execute("marker.add", json!({"target": "source"})).unwrap();
    let v = s.execute("source.inspect", json!({})).unwrap();
    let markers = v["markers"].as_array().unwrap();
    assert_eq!(markers.len(), 1, "{v}");
    assert!(markers[0]["color"].as_str().is_some_and(|name| !name.is_empty()), "{v}");
}

#[test]
fn n40_compound_history_retains_a_complete_step_and_the_previous_history_at_capacity() {
    for (limit, count) in [(200, 1), (2, 4)] {
        let mut s = Session::default();
        s.execute("file.newProject", json!({})).unwrap();
        s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24})).unwrap();
        let item = s.execute("item.newColorMatte", json!({"duration": 63504000000_i64})).unwrap()["item"].clone();
        s.history.limit = limit;
        for n in 0..limit + 5 {
            s.execute("clip.rename", json!({"id": item, "name": format!("Take {n}")})).unwrap();
        }
        let before = s.project.clone();
        let prior_steps: Vec<_> = s.history.undo.iter().skip(1).map(|entry| serde_json::to_value(&entry.1).unwrap()).collect();
        s.execute("sequence.newFromClip", json!({"items": vec![item; count]})).unwrap();
        let after = s.project.clone();
        assert_eq!(s.history.undo.len(), limit);
        let retained: Vec<_> = s.history.undo.iter().take(limit - 1).map(|entry| serde_json::to_value(&entry.1).unwrap()).collect();
        assert_eq!(retained, prior_steps, "one compound edit evicts only one old undo step");
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(serde_json::to_value(crate::ignoring_next_id((*s.project).clone(), &before)).unwrap(), serde_json::to_value(&before).unwrap());
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(serde_json::to_value(crate::ignoring_next_id((*s.project).clone(), &after)).unwrap(), serde_json::to_value(&after).unwrap());
    }
}

#[test]
fn n41_failed_automatic_placement_restores_project_state_and_history_at_capacity() {
    let mut s = Session::default();
    s.execute("file.newProject", json!({})).unwrap();
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "audio": 1})).unwrap();
    let item = s.execute("item.newColorMatte", json!({"duration": 127008000000_i64})).unwrap()["item"].clone();
    s.execute("timeline.place", json!({"item": item, "time": 0})).unwrap();
    s.history.limit = 2;
    for n in 0..3 {
        s.execute("clip.rename", json!({"id": item, "name": format!("Take {n}")})).unwrap();
    }
    let project = serde_json::to_vec(&s.project).unwrap();
    let state = serde_json::to_value(&s.state).unwrap();
    let undo = serde_json::to_value(&s.history.undo).unwrap();
    let counters = (s.history.pushed, s.history.dropped);
    assert!(s.execute("clip.automateToSequence", json!({"items": [item], "ignoreVideo": true, "overlap": 0})).is_err());
    assert_eq!(serde_json::to_vec(&s.project).unwrap(), project);
    assert_eq!(serde_json::to_value(&s.state).unwrap(), state);
    assert_eq!(serde_json::to_value(&s.history.undo).unwrap(), undo);
    assert_eq!((s.history.pushed, s.history.dropped), counters);
}

#[test]
fn n46_failed_sequence_from_clips_restores_content_context_and_history() {
    for (prior_edits, preceding_clip) in [(0, false), (0, true), (205, false), (205, true)] {
        let mut s = Session::default();
        s.execute("sequence.new", json!({"name": "Empty source", "width": 64, "height": 36, "fps": 24})).unwrap();
        let empty = s.state.active_sequence.unwrap();
        let item = s.execute("item.newColorMatte", json!({"duration": 127008000000_i64})).unwrap()["item"].clone();
        s.execute("sequence.nestSequences", json!({"on": false})).unwrap();
        for n in 0..prior_edits {
            s.execute("clip.rename", json!({"id": item, "name": format!("Take {n}")})).unwrap();
        }
        s.execute("clip.rename", json!({"id": item, "name": "Redo must survive"})).unwrap();
        s.execute("edit.undo", json!({})).unwrap();
        let project = serde_json::to_vec(&s.project).unwrap();
        let state = serde_json::to_value(&s.state).unwrap();
        let history = serde_json::to_value((&s.history.undo, &s.history.redo)).unwrap();
        let counters = (s.history.pushed, s.history.dropped, s.revision, s.events.len());
        let items = if preceding_clip { json!([item, empty.0]) } else { json!([empty.0]) };
        let error = s.execute("sequence.newFromClip", json!({"items": items})).unwrap_err();
        assert!(error.to_string().contains("no destination track"));
        assert_eq!(serde_json::to_vec(&s.project).unwrap(), project, "refusal must remove the partially created sequence");
        assert_eq!(serde_json::to_value(&s.state).unwrap(), state);
        assert_eq!(serde_json::to_value((&s.history.undo, &s.history.redo)).unwrap(), history);
        assert_eq!((s.history.pushed, s.history.dropped, s.revision, s.events.len()), counters);
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(s.project.item(ItemId(item.as_u64().unwrap())).unwrap().name, "Redo must survive");
        let before = s.project.clone();
        s.execute("sequence.newFromClip", json!({"items": [item]})).unwrap();
        assert_eq!(s.active_sequence().unwrap().video_tracks[0].items.len(), 1);
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(crate::ignoring_next_id((*s.project).clone(), &before), *before);
    }
}

#[test]
fn n42_consolidation_preserves_distinct_media_formats_and_subclip_picture() {
    for (width, height, fps) in [(128, 72, 24), (64, 36, 60)] {
        let mut s = Session::default();
        s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 1, "audio": 0})).unwrap();
        let first = s.execute("item.newColorMatte", json!({"color": {"rgb": "#FF0000"}, "duration": 254016000000_i64})).unwrap()["item"].clone();
        s.execute("sequence.new", json!({"width": width, "height": height, "fps": fps, "video": 1, "audio": 0})).unwrap();
        let second = s.execute("item.newColorMatte", json!({"color": {"rgb": "#FF0000"}, "duration": 254016000000_i64})).unwrap()["item"].clone();
        s.execute("project.select", json!({"items": [second]})).unwrap();
        let duplicate = s.execute("edit.duplicate", json!({})).unwrap()["items"][0].clone();
        let subclip = s.execute("clip.makeSubclip", json!({"id": duplicate, "startFrame": 3, "endFrame": 9})).unwrap()["item"].clone();
        s.execute("timeline.place", json!({"item": subclip, "time": 0})).unwrap();
        let before = crate::media_test_util::frame_rgba(&mut s, 2, 1.0);
        assert!(before.2.as_chunks::<4>().0.iter().all(|p| *p == [255, 0, 0, 255]));
        let result = s.execute("edit.consolidateDuplicates", json!({})).unwrap();
        let after = crate::media_test_util::frame_rgba(&mut s, 2, 1.0);
        assert!(after == before, "consolidating media must not change the subclip's actual rendered picture");
        assert_eq!(result["removed"], json!([duplicate]));
        assert!(s.project.item(ItemId(first.as_u64().unwrap())).is_some());
        s.execute("source.open", json!({"id": subclip})).unwrap();
        assert_eq!(s.execute("source.inspect", json!({})).unwrap()["media"], second);
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(s.execute("source.inspect", json!({})).unwrap()["media"], duplicate);
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(s.execute("source.inspect", json!({})).unwrap()["media"], second);
    }
}

#[test]
fn n43_repeated_cross_rate_paste_does_not_trim_the_preceding_linked_copy() {
    for command in ["edit.paste", "edit.pasteInsert"] {
        let mut s = Session::default();
        s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 1, "audio": 1})).unwrap();
        let item = s.execute("item.newBarsAndTone", json!({"duration": 508032000000_i64})).unwrap()["item"].clone();
        let ids = s
            .execute("timeline.place", json!({"item": item, "time": 0, "sourceIn": TICKS_PER_SECOND / 2, "duration": TICKS_PER_SECOND / 2}))
            .unwrap()["clips"]
            .clone();
        s.execute("timeline.select", json!({"clips": ids})).unwrap();
        s.execute("edit.copy", json!({})).unwrap();
        s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 25, "video": 1, "audio": 1})).unwrap();
        s.execute(command, json!({})).unwrap();
        let first = s.active_sequence().unwrap().video_tracks[0].items[0].clone();
        s.execute(command, json!({})).unwrap();
        let seq = s.active_sequence().unwrap();
        assert_eq!(serde_json::to_value(&seq.video_tracks[0].items[0]).unwrap(), serde_json::to_value(&first).unwrap());
        for track in [&seq.video_tracks[0], &seq.audio_tracks[0]] {
            let ranges: Vec<_> = track.items.iter().map(|clip| (clip.start.0, clip.duration.0, clip.source_in.0)).collect();
            assert_eq!(
                ranges,
                [
                    (0, 12 * TICKS_PER_SECOND / 25, TICKS_PER_SECOND / 2),
                    (12 * TICKS_PER_SECOND / 25, 12 * TICKS_PER_SECOND / 25, TICKS_PER_SECOND / 2)
                ]
            );
        }
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(s.active_sequence().unwrap().video_tracks[0].items.len(), 1);
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(s.active_sequence().unwrap().video_tracks[0].items.len(), 2);
    }
}

/// Cutting a finished passage and pasting it elsewhere keeps its transitions: the cross-dissolve
/// between its clips and the fades at its two ends, joined to the pasted clips. A transition to a
/// clip that was not copied stays behind.
#[test]
fn cut_and_paste_keep_the_transitions_of_the_clips() {
    const SECOND: i64 = TICKS_PER_SECOND;
    for command in ["edit.paste", "edit.pasteInsert"] {
        let mut s = Session::default();
        s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 2, "audio": 2})).unwrap();
        let item = s.execute("item.newBarsAndTone", json!({"duration": 20 * SECOND})).unwrap()["item"].clone();
        for (time, source) in [(0, 2), (2, 6), (4, 10)] {
            let place =
                json!({"item": item, "track": "V1", "audioTrack": "A1", "time": time * SECOND, "sourceIn": source * SECOND, "duration": 2 * SECOND});
            s.execute("timeline.place", place).unwrap();
        }
        let clips = |s: &Session| s.active_sequence().unwrap().video_tracks[0].items.iter().map(|clip| clip.id).collect::<Vec<_>>();
        let [a, b, c] = clips(&s)[..] else { panic!("three clips") };
        for (clip, edge) in [(a, "in"), (a, "out"), (c, "in"), (c, "out")] {
            s.execute("sequence.applyVideoTransition", json!({"clip": clip.0, "edge": edge, "duration": SECOND / 2})).unwrap();
        }
        s.execute(
            "sequence.applyAudioTransition",
            json!({"clip": s.active_sequence().unwrap().audio_tracks[0].items[0].id.0, "edge": "out", "duration": SECOND / 2}),
        )
        .unwrap();
        // Each transition by where it is and by the places of the clips it joins.
        let seen = |s: &Session, from: usize, audio: bool| {
            let q = s.active_sequence().unwrap();
            let track = if audio { &q.audio_tracks[0] } else { &q.video_tracks[0] };
            let at = |id: Option<_>| id.map(|id| track.items.iter().position(|clip| clip.id == id).unwrap() as i64 - from as i64);
            let base = track.items.get(from).map_or(0, |clip| clip.start.0);
            let rows = track.transitions.iter().map(|x| (x.start.0 - base, x.duration.0, at(x.from), at(x.to)));
            rows.filter(|row| row.2.unwrap_or(0) >= 0 && row.3.unwrap_or(0) >= 0).collect::<Vec<_>>()
        };
        let (whole, sound) = (seen(&s, 0, false), seen(&s, 0, true));
        assert_eq!((whole.len(), sound.len()), (4, 1), "{whole:?} {sound:?}");

        // The whole passage, moved ten seconds on.
        s.execute("timeline.select", json!({"clips": [a.0, b.0, c.0]})).unwrap();
        s.execute("edit.cut", json!({})).unwrap();
        assert!(clips(&s).is_empty() && s.active_sequence().unwrap().video_tracks[0].transitions.is_empty());
        s.execute("playhead.set", json!({"time": 10 * SECOND})).unwrap();
        s.execute(command, json!({})).unwrap();
        assert_eq!(clips(&s).len(), 3);
        assert_eq!((seen(&s, 0, false), seen(&s, 0, true)), (whole.clone(), sound.clone()), "{command}");
        // Again: the first copy keeps its own, and no id is used twice.
        s.execute(command, json!({})).unwrap();
        assert_eq!(seen(&s, 3, false), whole, "{command}");
        let ids: std::collections::BTreeSet<_> = s.active_sequence().unwrap().video_tracks[0].transitions.iter().map(|x| x.id).collect();
        assert_eq!(ids.len(), 8);
        s.active_sequence().unwrap().check().unwrap();

        // The first two clips alone: the dissolve to the third is not theirs.
        let two: Vec<_> = clips(&s)[..2].iter().map(|clip| clip.0).collect();
        s.execute("timeline.select", json!({"clips": two})).unwrap();
        s.execute("edit.copy", json!({})).unwrap();
        s.execute("playhead.set", json!({"time": 40 * SECOND})).unwrap();
        s.execute(command, json!({})).unwrap();
        assert_eq!(seen(&s, 6, false), whole[..2], "{command}");
    }
}

/// Pasted into a sequence of another frame rate, a transition lies on that sequence's frames, still
/// inside the clips it joins.
#[test]
fn a_transition_pasted_at_another_frame_rate_lies_on_its_frames() {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24})).unwrap();
    let item = s.execute("item.newBarsAndTone", json!({"duration": 10 * TICKS_PER_SECOND})).unwrap()["item"].clone();
    let from = kition_media_time::FrameRate::FPS_24;
    let place = |at, length| json!({"item": item, "track": "V1", "audioTrack": "A1", "time": from.tick_of(at).0, "sourceIn": TICKS_PER_SECOND, "duration": from.tick_of(length).0});
    s.execute("timeline.place", place(0, 25)).unwrap();
    s.execute("timeline.place", place(25, 31)).unwrap();
    let clips: Vec<_> = s.active_sequence().unwrap().video_tracks[0].items.iter().map(|clip| clip.id.0).collect();
    for (clip, edge) in [(0, "in"), (0, "out"), (1, "out")] {
        s.execute("sequence.applyVideoTransition", json!({"clip": clips[clip], "edge": edge, "duration": from.tick_of(7).0})).unwrap();
    }
    s.execute("timeline.select", json!({"clips": clips})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    let rate = kition_media_time::FrameRate::new(50, 1);
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 50})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    let q = s.active_sequence().unwrap();
    let track = &q.video_tracks[0];
    assert_eq!((track.items.len(), track.transitions.len()), (2, 3));
    for transition in &track.transitions {
        assert_eq!((rate.snap_nearest(transition.start), rate.snap_nearest(transition.end())), (transition.start, transition.end()));
        let joined = [transition.from, transition.to].into_iter().flatten().map(|id| track.item(id).unwrap());
        let (start, end) = joined.fold((Tick::MAX, Tick::ZERO), |(start, end), clip| (start.min(clip.start), end.max(clip.end())));
        assert!(start <= transition.start && transition.end() <= end, "{transition:?}");
    }
    q.check().unwrap();
}

/// A transition of one frame of a fast sequence is less than half a frame of a slow one: it keeps
/// one frame there, on its clips, where another transition does not have it.
#[test]
fn a_short_transition_pasted_at_a_slower_frame_rate_keeps_a_frame() {
    let (fast, slow) = (kition_media_time::FrameRate::new(60, 1), kition_media_time::FrameRate::FPS_24);
    // Clips of these lengths side by side, with one-frame transitions at these edges, copied.
    let copied = |lengths: &[i64], edges: &[(usize, &str)]| {
        let mut s = Session::default();
        s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 60})).unwrap();
        let item = s.execute("item.newBarsAndTone", json!({"duration": 20 * TICKS_PER_SECOND})).unwrap()["item"].clone();
        let mut at = 0;
        for (index, length) in lengths.iter().enumerate() {
            let place = json!({"item": item, "track": "V1", "audioTrack": "A1", "time": fast.tick_of(at).0,
                               "sourceIn": (2 + 5 * index as i64) * TICKS_PER_SECOND, "duration": fast.tick_of(*length).0});
            s.execute("timeline.place", place).unwrap();
            at += length;
        }
        let q = s.active_sequence().unwrap();
        let ids = |track: &kition_film_project::Track| track.items.iter().map(|clip| clip.id.0).collect::<Vec<_>>();
        let (video, audio) = (ids(&q.video_tracks[0]), ids(&q.audio_tracks[0]));
        for (command, clips) in [("sequence.applyVideoTransition", &video), ("sequence.applyAudioTransition", &audio)] {
            for (clip, edge) in edges {
                let fade = json!({"clip": clips[*clip], "edge": edge, "align": "start", "duration": fast.tick_of(1).0});
                s.execute(command, fade).unwrap();
            }
        }
        let both = [video, audio].concat();
        s.execute("timeline.select", json!({"clips": both})).unwrap();
        s.execute("edit.copy", json!({})).unwrap();
        s
    };
    // The frames of each track's transitions once it is pasted at the slower rate.
    let pasted = |s: &mut Session, command: &str| {
        s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24})).unwrap();
        s.execute("playhead.set", json!({"time": 0})).unwrap();
        s.execute(command, json!({})).unwrap();
        let q = s.active_sequence().unwrap();
        q.check().unwrap();
        [&q.video_tracks[0], &q.audio_tracks[0]].map(|track| {
            let on = |x: &kition_film_project::Transition| (slow.frame_at(x.start), slow.frame_at(x.end()), x.from.is_some(), x.to.is_some());
            track.transitions.iter().map(on).collect::<Vec<_>>()
        })
    };
    let edges = [(0, "in"), (0, "out"), (1, "out")];
    let mut s = copied(&[60, 60], &edges);
    for command in ["edit.paste", "edit.pasteInsert"] {
        let frames = vec![(0, 1, false, true), (24, 25, true, true), (47, 48, true, false)];
        assert_eq!(pasted(&mut s, command), [frames.clone(), frames], "{command}");
    }
    // Two frames become one, which the fade that still has a length holds.
    let mut s = copied(&[2], &edges[..2]);
    assert_eq!(pasted(&mut s, "edit.paste"), [vec![(0, 1, true, false)], vec![(0, 1, true, false)]]);
}

#[test]
fn n44_cross_rate_paste_refuses_clips_that_cannot_occupy_a_destination_frame_atomically() {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 60, "video": 1, "audio": 1})).unwrap();
    let source = s.state.active_sequence.unwrap();
    let item = s.execute("item.newBarsAndTone", json!({"duration": 254016000000_i64})).unwrap()["item"].clone();
    let ids = s.execute("timeline.place", json!({"item": item, "time": 0, "duration": 2 * TICKS_PER_SECOND / 60})).unwrap()["clips"].clone();
    s.execute("timeline.select", json!({"clips": ids})).unwrap();
    s.execute("sequence.addEdit", json!({"frame": 1})).unwrap();
    let clips: Vec<_> = s.active_sequence().unwrap().video_tracks[0].items.iter().map(|clip| clip.id.0).collect();
    s.execute("timeline.select", json!({"clips": clips})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 1, "audio": 1})).unwrap();
    let destination = s.state.active_sequence.unwrap();
    let before = serde_json::to_vec(&s.project).unwrap();
    let history = serde_json::to_value(&s.history.undo).unwrap();
    for command in ["edit.paste", "edit.pasteInsert"] {
        assert!(s.execute(command, json!({})).is_err());
        assert_eq!(serde_json::to_vec(&s.project).unwrap(), before);
        assert_eq!(serde_json::to_value(&s.history.undo).unwrap(), history);
    }
    // A single short clip still occupies one complete frame; only colliding cuts are refused.
    s.execute("sequence.open", json!({"id": source.0})).unwrap();
    let first = s.active_sequence().unwrap().video_tracks[0].items[0].id;
    s.execute("timeline.select", json!({"clips": [first.0]})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    s.execute("sequence.open", json!({"id": destination.0})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    assert_eq!(s.active_sequence().unwrap().video_tracks[0].items[0].duration.0, TICKS_PER_SECOND / 24);
}

#[test]
fn n45_cross_rate_paste_quantizes_shared_boundaries_without_creating_gaps_or_overlaps() {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 1, "audio": 1})).unwrap();
    let item = s.execute("item.newBarsAndTone", json!({"duration": 508032000000_i64})).unwrap()["item"].clone();
    for time in [0, TICKS_PER_SECOND / 2] {
        s.execute("timeline.place", json!({"item": item, "time": time, "sourceIn": time, "duration": TICKS_PER_SECOND / 2})).unwrap();
    }
    let clips: Vec<_> = s.active_sequence().unwrap().video_tracks[0].items.iter().map(|clip| clip.id.0).collect();
    s.execute("timeline.select", json!({"clips": clips})).unwrap();
    s.execute("marker.copyPasteIncludesSequenceMarkers", json!({"on": true})).unwrap();
    s.execute("marker.add", json!({"target": "program", "frame": 12, "name": "Shared cut"})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 25, "video": 1, "audio": 1})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    let q = s.active_sequence().unwrap();
    assert_eq!(q.markers[0].start.0, 12 * TICKS_PER_SECOND / 25);
    for track in [&q.video_tracks[0], &q.audio_tracks[0]] {
        let ranges: Vec<_> = track.items.iter().map(|clip| (clip.start.0, clip.end().0)).collect();
        assert_eq!(ranges, [(0, 12 * TICKS_PER_SECOND / 25), (12 * TICKS_PER_SECOND / 25, TICKS_PER_SECOND)]);
    }
}

/// Effects run through a frame hold unless Hold Filters is on, so a key made at the playhead belongs
/// to the time under it, not to the held frame.
#[test]
fn keys_on_a_held_clip_follow_the_playhead_unless_hold_filters_is_on() {
    use kition_film_project::Param;
    type Prepare = fn(&mut Session, u64);
    type Write = fn(&mut Session, u64, usize);
    type Keyed = fn(&TrackItem) -> &Param;
    fn layer(it: &TrackItem) -> usize {
        kition_film_project::graphic::layer_indices(&it.effects)[0]
    }
    let routes: [(&str, Prepare, Write, Keyed); 5] = [
        (
            "a parameter set at a time",
            |_, _| {},
            |s, c, n| {
                let t = s.playhead().0;
                s.execute("effect.setParam", json!({"clip": c, "effect": "motion", "param": "scale", "value": 0.5 + n as f64, "time": t})).unwrap();
            },
            |it| it.effect("motion").unwrap().param("scale").unwrap(),
        ),
        (
            "a nudge",
            |s, c| {
                s.execute("effect.setParam", json!({"clip": c, "effect": "motion", "param": "position", "value": [32, 18]})).unwrap();
                s.execute("effect.toggleAnimation", json!({"clip": c, "effect": "motion", "param": "position"})).unwrap();
            },
            |s, _, _| drop(s.execute("graphics.nudgeRight", json!({})).unwrap()),
            |it| it.effect("motion").unwrap().param("position").unwrap(),
        ),
        (
            "a mask's path",
            |s, c| {
                s.execute("mask.add", json!({"clip": c, "effect": "opacity", "shape": "polygon", "center": [32, 18], "size": [20, 20]})).unwrap();
                s.execute("effect.toggleAnimation", json!({"clip": c, "effect": "opacity", "mask": 0, "param": "path"})).unwrap();
            },
            |s, _, _| drop(s.execute("mask.translate", json!({"delta": [1, 0]})).unwrap()),
            |it| &it.effect("opacity").unwrap().masks[0].path,
        ),
        (
            "the clip mixer",
            |_, _| {},
            |s, c, n| {
                let v = 0.25 * (n + 1) as f64;
                s.execute("clipMixer.set", json!({"clip": c, "effect": "opacity", "param": "opacity", "value": v, "keyframe": true})).unwrap();
            },
            |it| it.effect("opacity").unwrap().param("opacity").unwrap(),
        ),
        (
            "a title's layer",
            |s, c| {
                let at = layer(&clip(s, c));
                s.execute("effect.toggleAnimation", json!({"clip": c, "effect": at, "param": "rotation"})).unwrap();
            },
            |s, c, n| drop(s.execute("graphics.set", json!({"clip": c, "props": {"rotation": 10 * (n + 1)}})).unwrap()),
            |it| it.effects[layer(it)].param("rotation").unwrap(),
        ),
    ];
    for (name, prepare, write, keyed) in routes {
        for hold_filters in [false, true] {
            let mut s = Session::default();
            s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 1, "audio": 0})).unwrap();
            let c = if name == "a title's layer" {
                s.execute("graphics.newText", json!({"time": 0})).unwrap()["clip"].as_u64().unwrap()
            } else {
                let matte = s.execute("item.newColorMatte", json!({"color": {"rgb": "#FF0000"}, "duration": 2 * TICKS_PER_SECOND})).unwrap();
                s.execute("timeline.place", json!({"item": matte["item"], "time": 0})).unwrap();
                v1(&s)[0].id.0
            };
            let rate = s.sequence_rate();
            select(&mut s, &[c]);
            s.set_playhead(rate.tick_of(5));
            s.execute("clip.frameHoldOptions", json!({"holdOn": "playhead", "holdFilters": hold_filters})).unwrap();
            let held = clip(&s, c);
            let times = [3, 9, 15].map(|frame| rate.tick_of(frame));
            s.set_playhead(times[0]);
            prepare(&mut s, c);
            for (n, t) in times.into_iter().enumerate() {
                s.set_playhead(t);
                write(&mut s, c, n);
            }
            let after = clip(&s, c);
            let keys: Vec<Tick> = keyed(&after).keyframes.iter().map(|key| key.time).collect();
            let wanted = if hold_filters { vec![held.frame_hold.unwrap()] } else { times.map(|t| held.moving_source_time_at(t)).to_vec() };
            assert_eq!(keys, wanted, "{name}, Hold Filters {hold_filters}");
        }
    }
}

/// With the playhead at a clip's end its last tick is keyed, whichever command writes the key, and that is where
/// the panels read the value. A parameter and the clip mixer of a clip that plays forward take the end itself when it
/// is asked for, wherever the playhead is; a mask and a title's layer take the last tick, as all of them do on a
/// reversed clip, whose end has no media time of its own.
#[test]
fn the_playhead_at_the_end_of_a_clip_keys_its_last_tick_from_every_command() {
    use kition_film_project::Param;
    type Write = fn(&mut Session, u64, Option<i64>);
    type Keyed = fn(&TrackItem) -> &Param;
    fn with(mut params: serde_json::Value, time: Option<i64>) -> serde_json::Value {
        if let Some(time) = time {
            params["time"] = json!(time);
        }
        params
    }
    fn layer(it: &TrackItem) -> usize {
        kition_film_project::graphic::layer_indices(&it.effects)[0]
    }
    let routes: [(&str, serde_json::Value, Write, Keyed); 4] = [
        (
            "a parameter",
            json!({"effect": "motion", "param": "scale"}),
            |s, c, t| drop(s.execute("effect.setParam", with(json!({"clip": c, "effect": "motion", "param": "scale", "value": 0.5}), t)).unwrap()),
            |it| it.effect("motion").unwrap().param("scale").unwrap(),
        ),
        (
            "the clip mixer",
            json!({"effect": "opacity", "param": "opacity"}),
            |s, c, t| {
                drop(s.execute("clipMixer.set", with(json!({"clip": c, "effect": "opacity", "param": "opacity", "value": 0.5}), t)).unwrap());
            },
            |it| it.effect("opacity").unwrap().param("opacity").unwrap(),
        ),
        (
            "a mask's path",
            json!({"effect": "opacity", "mask": 0, "param": "path"}),
            |s, _, t| drop(s.execute("mask.translate", with(json!({"delta": [1, 0]}), t)).unwrap()),
            |it| &it.effect("opacity").unwrap().masks[0].path,
        ),
        (
            "a title's layer",
            json!({"param": "rotation"}),
            |s, c, t| drop(s.execute("graphics.set", with(json!({"clip": c, "props": {"rotation": 30}}), t)).unwrap()),
            |it| it.effects[layer(it)].param("rotation").unwrap(),
        ),
    ];
    for (name, animate, write, keyed) in routes {
        for (reverse, asked) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut s = Session::default();
            s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 1, "audio": 0})).unwrap();
            let c = if name == "a title's layer" {
                s.execute("graphics.newText", json!({"time": 0})).unwrap()["clip"].as_u64().unwrap()
            } else {
                let matte = s.execute("item.newColorMatte", json!({"color": {"rgb": "#FF0000"}, "duration": 2 * TICKS_PER_SECOND})).unwrap();
                s.execute("timeline.place", json!({"item": matte["item"], "time": 0})).unwrap();
                v1(&s)[0].id.0
            };
            select(&mut s, &[c]);
            if name == "a mask's path" {
                s.execute("mask.add", json!({"clip": c, "effect": "opacity", "shape": "polygon", "center": [32, 18], "size": [20, 20]})).unwrap();
            }
            s.edit("Reverse", |p, st| {
                let clip = p.sequence_mut(st.active_sequence.unwrap()).unwrap().find_item_mut(kition_film_project::ClipId(c)).unwrap().1;
                clip.reverse = reverse;
                Ok(())
            })
            .unwrap();
            s.execute("clip.frameHoldOptions", json!({"holdOn": "in", "holdFilters": false})).unwrap();
            let mut animate = animate.clone();
            animate["clip"] = json!(c);
            if name == "a title's layer" {
                animate["effect"] = json!(layer(&clip(&s, c)));
            }
            s.set_playhead(Tick::ZERO);
            s.execute("effect.toggleAnimation", animate).unwrap();

            let before = clip(&s, c);
            let end = before.end();
            // a time that is asked for counts, and not where the playhead is
            s.set_playhead(if asked { before.start } else { end });
            write(&mut s, c, asked.then_some(end.0));
            let after = clip(&s, c);
            let first = before.source_in;
            let very_end = asked && matches!(name, "a parameter" | "the clip mixer");
            let wanted = if reverse { first } else { first + before.duration - Tick(i64::from(!very_end)) };
            let label = format!("{name}, reversed {reverse}, asked for {asked}");
            let mut keys: Vec<Tick> = keyed(&after).keyframes.iter().map(|key| key.time).collect();
            keys.sort();
            let mut both = vec![before.key_time(Tick::ZERO, None), wanted];
            both.sort();
            assert_eq!(keys, both, "{label}");
            // The value there, read as the effect panel reads it with the playhead at the end.
            let written = keyed(&after).keyframes.iter().find(|key| key.time == wanted).unwrap().value.clone();
            if !very_end || reverse {
                assert_eq!(keyed(&after).value_at(after.key_time(end, None)), written, "{label}");
            }
        }
    }
}

/// A title that has a key on its last tick: a value set at a time past its end, or at the end, is that key's, so
/// the title turns towards it all the way.
#[test]
fn a_time_past_the_end_of_a_title_sets_the_key_of_its_last_tick() {
    for time in [2 * TICKS_PER_SECOND, 3 * TICKS_PER_SECOND] {
        let mut s = Session::default();
        s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 1, "audio": 0})).unwrap();
        let c = s.execute("graphics.newText", json!({"time": 0, "duration": 2 * TICKS_PER_SECOND})).unwrap()["clip"].as_u64().unwrap();
        let layer = kition_film_project::graphic::layer_indices(&clip(&s, c).effects)[0];
        let rotate = |by: f64, time: i64| json!({"clip": c, "props": {"rotation": by}, "time": time});
        s.set_playhead(Tick::ZERO);
        s.execute("effect.toggleAnimation", json!({"clip": c, "effect": layer, "param": "rotation"})).unwrap();
        s.execute("graphics.set", rotate(0.0, 2 * TICKS_PER_SECOND - 1)).unwrap();
        s.execute("graphics.set", rotate(90.0, time)).unwrap();
        let after = clip(&s, c);
        let keys: Vec<_> = after.effects[layer].param("rotation").unwrap().keyframes.iter().map(|k| (k.time, k.value.as_f64())).collect();
        let first = after.source_in;
        assert_eq!(keys, [(first, Some(0.0)), (first + Tick(2 * TICKS_PER_SECOND - 1), Some(90.0))], "{time}");
    }
}
