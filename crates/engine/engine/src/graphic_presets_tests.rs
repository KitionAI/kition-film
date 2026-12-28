use serde_json::{Value, json};

use crate::Session;
use crate::media_test_util::tmp_dir;
use kition_film_project::graphic::LayerContent;
use kition_film_project::{ClipId, ParamValue, TrackItem};
use kition_film_render::graphic_clip::{item_layer_specs, layer_bounds};
use kition_media_time::Tick;

fn demo(dir: &str) -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s.prefs_path = Some(tmp_dir(dir).join("prefs.json"));
    // far after the demo clips, so graphics have free tracks around them
    s.execute("playhead.set", json!({"time": 152409600000000_i64})).unwrap();
    s
}

fn item(s: &Session, clip: ClipId) -> TrackItem {
    s.active_sequence().unwrap().find_item(clip).unwrap().1.clone()
}

fn canvas(s: &Session) -> (u32, u32) {
    let q = s.active_sequence().unwrap();
    (q.settings.width, q.settings.height)
}

fn texts(s: &Session, clip: ClipId) -> Vec<String> {
    let it = item(s, clip);
    item_layer_specs(&it, it.source_in, canvas(s))
        .into_iter()
        .filter_map(|(_, sp)| match sp.content {
            LayerContent::Text(t) => Some(t.text),
            _ => None,
        })
        .collect()
}

fn clip_of(v: &Value) -> ClipId {
    ClipId(v["clip"].as_u64().unwrap())
}

fn history_fixture(edits: usize) -> (Session, Value) {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24})).unwrap();
    let matte = s.execute("item.newColorMatte", json!({"duration": 127008000000_i64})).unwrap()["item"].clone();
    for n in 0..edits {
        s.execute("clip.rename", json!({"id": matte, "name": format!("Take {n}")})).unwrap();
    }
    (s, matte)
}

fn refusal_snapshot(s: &Session) -> Value {
    json!({"project": s.project, "state": s.state, "undo": s.history.undo, "redo": s.history.redo,
        "pushed": s.history.pushed, "dropped": s.history.dropped, "revision": s.revision, "events": s.events.len()})
}

#[test]
fn n47_preset_apply_and_multiple_properties_are_complete_history_steps_at_capacity() {
    for edits in [0, 205] {
        let (mut s, _) = history_fixture(edits);
        let before = s.project.clone();
        let undo = s.history.undo.clone();
        let clip = clip_of(
            &s.execute("graphics.preset.apply", json!({"preset": "builtin:title-centered", "values": {"title": "First", "subtitle": "Second"}}))
                .unwrap(),
        );
        assert_eq!(texts(&s, clip), vec!["First", "Second"]);
        let after = s.project.clone();
        let expected_old = &undo[usize::from(undo.len() >= s.history.limit)..];
        assert!(
            serde_json::to_value(&s.history.undo[..s.history.undo.len() - 1]).unwrap() == serde_json::to_value(expected_old).unwrap(),
            "one compound edit evicts at most one old step"
        );
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(serde_json::to_value(crate::ignoring_next_id((*s.project).clone(), &before)).unwrap(), serde_json::to_value(&before).unwrap());
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(serde_json::to_value(crate::ignoring_next_id((*s.project).clone(), &after)).unwrap(), serde_json::to_value(&after).unwrap());
        s.execute("graphics.preset.set", json!({"clip": clip.0, "values": {"title": "Changed", "subtitle": "Also changed"}})).unwrap();
        assert_eq!(texts(&s, clip), vec!["Changed", "Also changed"]);
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(serde_json::to_value(crate::ignoring_next_id((*s.project).clone(), &after)).unwrap(), serde_json::to_value(&after).unwrap());
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(texts(&s, clip), vec!["Changed", "Also changed"]);
    }
}

#[test]
fn n48_invalid_preset_properties_restore_content_context_and_redo() {
    for edits in [0, 205] {
        for apply in [true, false] {
            let (mut s, matte) = history_fixture(edits);
            let clip =
                if apply { None } else { Some(clip_of(&s.execute("graphics.preset.apply", json!({"preset": "builtin:title-centered"})).unwrap())) };
            s.execute("clip.rename", json!({"id": matte, "name": "Redo survives"})).unwrap();
            s.execute("edit.undo", json!({})).unwrap();
            let before = refusal_snapshot(&s);
            let command = if apply { "graphics.preset.apply" } else { "graphics.preset.set" };
            let error = s
                .execute(
                    command,
                    json!({"preset": "builtin:title-centered", "clip": clip.map(|c| c.0), "values": {"title": "Must roll back", "zz_unknown": "invalid"}}),
                )
                .unwrap_err();
            assert!(error.to_string().contains("zz_unknown"));
            assert!(refusal_snapshot(&s) == before, "{command} changed content, editor state or history on refusal after {edits} edits");
            s.execute("edit.redo", json!({})).unwrap();
            assert_eq!(s.project.item(kition_film_project::ItemId(matte.as_u64().unwrap())).unwrap().name, "Redo survives");
        }
    }
}

#[test]
fn n49_caption_upgrade_is_one_complete_step_at_history_capacity() {
    for edits in [0, 205] {
        let (mut s, _) = history_fixture(edits);
        s.execute("caption.add", json!({"text": "First", "time": 0, "duration": 254016000000_i64})).unwrap();
        s.execute("caption.add", json!({"text": "Second", "time": 508032000000_i64, "duration": 254016000000_i64})).unwrap();
        let captions: Vec<_> = s.active_sequence().unwrap().caption_tracks[0].captions.iter().map(|c| c.id.0).collect();
        let before = s.project.clone();
        let out = s.execute("graphics.upgradeCaption", json!({"captions": captions})).unwrap();
        assert_eq!(out["upgraded"], 2);
        assert!(s.active_sequence().unwrap().caption_tracks[0].captions.is_empty());
        let after = s.project.clone();
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(serde_json::to_value(crate::ignoring_next_id((*s.project).clone(), &before)).unwrap(), serde_json::to_value(&before).unwrap());
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(serde_json::to_value(crate::ignoring_next_id((*s.project).clone(), &after)).unwrap(), serde_json::to_value(&after).unwrap());
    }
}

#[test]
fn n50_locked_caption_upgrade_refuses_without_leaving_graphics_or_losing_redo() {
    for edits in [0, 205] {
        let (mut s, matte) = history_fixture(edits);
        s.execute("caption.add", json!({"text": "Locked caption", "time": 0, "duration": 254016000000_i64})).unwrap();
        let caption = s.active_sequence().unwrap().caption_tracks[0].captions[0].id;
        s.execute("caption.setTrack", json!({"track": "C1", "locked": true})).unwrap();
        s.execute("clip.rename", json!({"id": matte, "name": "Redo survives"})).unwrap();
        s.execute("edit.undo", json!({})).unwrap();
        let before = refusal_snapshot(&s);
        assert!(s.execute("graphics.upgradeCaption", json!({"captions": [caption.0]})).is_err());
        assert!(refusal_snapshot(&s) == before, "refusing a locked caption left a graphic or changed history");
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(s.project.item(kition_film_project::ItemId(matte.as_u64().unwrap())).unwrap().name, "Redo survives");
        s.execute("caption.setTrack", json!({"track": "C1", "locked": false})).unwrap();
        assert_eq!(s.execute("graphics.upgradeCaption", json!({"captions": [caption.0]})).unwrap()["upgraded"], 1);
    }
}

#[test]
fn n51_export_preset_preserves_project_and_history_with_or_without_redo() {
    for edits in [0, 205] {
        for redo in [false, true] {
            let (mut s, _) = history_fixture(0);
            let clip = clip_of(&s.execute("graphics.newText", json!({"text": "Original 标题"})).unwrap());
            s.execute("graphics.newText", json!({"clip": clip.0, "text": "Subtitle"})).unwrap();
            for n in 0..edits {
                s.execute("graphics.setText", json!({"clip": clip.0, "layer": 0, "text": format!("Take {n}")})).unwrap();
            }
            if redo {
                s.execute("graphics.setText", json!({"clip": clip.0, "layer": 0, "text": "Redo survives"})).unwrap();
                s.execute("edit.undo", json!({})).unwrap();
            }
            s.saved_revision = s.revision;
            let before = refusal_snapshot(&s);
            let original_texts = texts(&s, clip);
            let dir = tmp_dir("gt-export-history");
            let path = dir.join("snapshot.fcgt");
            let blocked = dir.join("missing").join("snapshot.fcgt");
            assert!(s.execute("graphics.preset.export", json!({"clip": clip.0, "name": "Snapshot", "path": blocked})).is_err());
            assert!(!blocked.exists());
            assert!(refusal_snapshot(&s) == before, "failed export changes nothing");
            let params = json!({"clip": clip.0, "name": "Snapshot", "path": path});
            s.execute("graphics.preset.export", params.clone()).unwrap();
            assert!(refusal_snapshot(&s) == before, "export changed project/history after {edits} edits, redo={redo}");
            assert!(!s.is_dirty(), "export does not dirty a saved project");
            let bytes = std::fs::read(&path).unwrap();
            let preset = kition_film_project::graphic_preset::GraphicPreset::from_bytes(&bytes).unwrap();
            assert_eq!(preset.controls.len(), 2);
            assert!(preset.controls.iter().all(|c| c.layer != 0));
            assert_ne!(preset.controls[0].layer, preset.controls[1].layer);
            s.execute("graphics.preset.export", params).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), bytes, "repeat export is deterministic");
            assert!(refusal_snapshot(&s) == before);
            // The exported controls work without assigning their IDs back into the source clip.
            let applied = clip_of(&s.execute("graphics.preset.apply", json!({"preset": path})).unwrap());
            assert_eq!(texts(&s, applied), original_texts);
            s.execute("graphics.preset.set", json!({"clip": applied.0, "control": "text1", "value": "Independent copy"})).unwrap();
            assert_eq!(texts(&s, applied)[0], "Independent copy");
            assert_eq!(texts(&s, clip), original_texts);
        }
    }
}

#[test]
fn preset_export_install_apply_round_trip() {
    let mut s = demo("gt-export");
    let c = clip_of(&s.execute("graphics.newText", json!({"text": "Headline", "position": [200, 900]})).unwrap());
    s.execute("graphics.newText", json!({"text": "Subhead", "clip": c.0, "position": [200, 960], "fontSize": 40})).unwrap();
    s.execute("graphics.newShape", json!({"shape": "rectangle", "clip": c.0, "frame": {"x": 150, "y": 845, "width": 500, "height": 150}})).unwrap();
    s.execute("graphics.arrangeLayer", json!({"clip": c.0, "layer": 2, "to": "back"})).unwrap();
    s.execute("graphics.setRoll", json!({"clip": c.0, "mode": "crawlLeft", "startOffScreen": true})).unwrap();
    let r = s
        .execute(
            "graphics.preset.export",
            json!({"clip": c.0, "name": "Show Lower Third", "category": "Lower Thirds", "controls": [
                {"layer": 1, "param": "text", "name": "Headline"},
                {"layer": "Subhead", "param": "text", "name": "Subhead"},
                {"layer": 0, "param": "fillColor", "name": "Box Color"},
                {"layer": 1, "param": "fontSize", "name": "Headline Size", "min": 20, "max": 200},
                {"layer": 2, "param": "enabled", "name": "Show Subhead"},
            ]}),
        )
        .unwrap();
    let path = r["path"].as_str().unwrap().to_string();
    assert!(path.ends_with("show-lower-third.fcgt"), "{path}");
    assert_eq!(r["controls"].as_array().unwrap().len(), 5);
    assert_eq!(r["controls"][3]["kind"], "slider");
    assert_eq!(r["controls"][4]["kind"], "checkbox");
    // the file is our documented JSON format
    let file: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(file["format"], "kition-film.graphicPreset");
    assert_eq!(file["version"], 1);
    assert_eq!(file["graphic"]["roll"]["mode"], "crawlLeft");

    // install into another user's library
    let mut s2 = demo("gt-install");
    let ins = s2.execute("graphics.preset.install", json!({"path": path})).unwrap();
    assert_eq!(ins["id"], "user:show-lower-third");
    let list = s2.execute("graphics.preset.list", json!({"query": "lower third", "source": "user"})).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    let all = s2.execute("graphics.preset.list", json!({})).unwrap();
    assert!(all.as_array().unwrap().len() >= 9, "built-ins and the user preset");
    let undo_before = s2.history.undo.len();
    let a = s2
        .execute(
            "graphics.preset.apply",
            json!({"preset": "Show Lower Third", "values": {"Headline": "Breaking News", "Box Color": {"rgb": "#FF0000"}, "headline_size": 500}}),
        )
        .unwrap();
    assert_eq!(s2.history.undo.len(), undo_before + 1, "one undo step");
    let c2 = clip_of(&a);
    assert_eq!(texts(&s2, c2), vec!["Breaking News", "Subhead"]);
    let it = item(&s2, c2);
    assert_eq!(it.graphic.as_ref().unwrap().roll.mode, kition_film_project::RollMode::CrawlLeft);
    let ctl = s2.execute("graphics.preset.controls", json!({"clip": c2.0})).unwrap();
    assert_eq!(ctl["controls"][0]["value"], "Breaking News");
    assert_eq!(ctl["controls"][2]["value"], json!({"rgb": "#FF0000"}));
    assert_eq!(ctl["controls"][3]["value"], 200.0, "slider clamped to its range");
    s2.execute("graphics.preset.set", json!({"clip": c2.0, "control": "Show Subhead", "value": false})).unwrap();
    let ctl = s2.execute("graphics.preset.controls", json!({"clip": c2.0})).unwrap();
    assert_eq!(ctl["controls"][4]["value"], false);
    s2.execute("edit.undo", json!({})).unwrap();
    s2.execute("edit.undo", json!({})).unwrap();
    assert!(s2.active_sequence().unwrap().find_item(c2).is_none(), "undo removes the applied preset");
    // unknown property
    assert!(s2.execute("graphics.preset.apply", json!({"preset": "Show Lower Third", "values": {"Nope": 1}})).is_err());
    assert!(s2.active_sequence().unwrap().video_tracks.iter().all(|t| t.items.iter().all(|i| i.name != "Show Lower Third")));
    // remove
    s2.execute("graphics.preset.delete", json!({"preset": "user:show-lower-third"})).unwrap();
    assert!(s2.execute("graphics.preset.list", json!({"source": "user"})).unwrap().as_array().unwrap().is_empty());
}

#[test]
fn mogrt_files_are_never_read() {
    let mut s = demo("gt-mogrt");
    let d = tmp_dir("gt-mogrt-files");
    let m = d.join("fancy.mogrt");
    std::fs::write(&m, b"PK\x03\x04whatever").unwrap();
    let e = s.execute("graphics.preset.install", json!({"path": m.to_string_lossy()})).unwrap_err().to_string();
    assert!(e.contains(".mogrt"), "{e}");
    // a ZIP renamed to .fcgt is refused too
    let z = d.join("renamed.fcgt");
    std::fs::write(&z, b"PK\x03\x04whatever").unwrap();
    let e = s.execute("graphics.preset.install", json!({"path": z.to_string_lossy()})).unwrap_err().to_string();
    assert!(e.contains("does not read"), "{e}");
}

#[test]
fn builtin_presets_apply_and_thumbnail() {
    let mut s = demo("gt-builtin");
    let list = s.execute("graphics.preset.list", json!({"category": "Callouts"})).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 2);
    for e in s.execute("graphics.preset.list", json!({"source": "builtin"})).unwrap().as_array().unwrap().clone() {
        let id = e["id"].as_str().unwrap();
        let r = s.execute("graphics.preset.apply", json!({"preset": id})).unwrap();
        assert!(!texts(&s, clip_of(&r)).is_empty(), "{id}");
        let th = s.execute("graphics.preset.thumbnail", json!({"preset": id, "width": 160})).unwrap();
        assert_eq!((th["width"].as_u64(), th["height"].as_u64()), (Some(160), Some(90)));
        let png = kition_film_project::graphic_preset::base64_decode(th["pngBase64"].as_str().unwrap()).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        let (_, _, rgba) = super::thumbnail(&super::find_preset(&s, id).unwrap().preset, 160);
        assert!(rgba.chunks(4).filter(|p| p[3] > 128).count() > 50, "{id}: the thumbnail shows something");
        s.execute("playhead.set", json!({"time": (600 + 20 * s.history.undo.len()) as i64 * 254_016_000_000})).unwrap();
    }
}

#[test]
fn responsive_time_protects_intro_and_outro_when_trimmed() {
    let mut s = demo("gt-time");
    let c = clip_of(&s.execute("graphics.newText", json!({"text": "Fade", "duration": 1270080000000_i64})).unwrap());
    let sec = |x: f64| Tick::from_seconds_f64(x);
    // opacity: 0 → 1 over the first second, 1 → 0 over the last
    s.edit_sequence("kf", |q, _, _| {
        let (_, it) = q.find_item_mut(c).unwrap();
        let (si, d) = (it.source_in, it.duration);
        let e = it.effects.iter_mut().find(|e| e.effect == "graphicText").unwrap();
        let p = e.params.get_mut("opacity").unwrap();
        p.toggle_animation(si);
        p.set_at(si, ParamValue::Float(0.0));
        for (t, v) in [(si + sec(1.0), 1.0), (si + d - sec(1.0), 1.0), (si + d, 0.0)] {
            p.set_at(t, ParamValue::Float(v));
        }
        Ok(())
    })
    .unwrap();
    s.execute("graphics.setResponsiveTime", json!({"clip": c.0, "intro": 254016000000_i64, "outro": 254016000000_i64})).unwrap();
    // opacity (0..1) at clip-relative `u` seconds, or `u` seconds before the clip end
    let op = |s: &Session, u: f64| {
        let it = item(s, c);
        let sp = item_layer_specs(&it, it.source_in + sec(u), canvas(s));
        sp[0].1.transform.opacity as f64
    };
    let op_end = |s: &Session, before: f64| {
        let it = item(s, c);
        let d = it.duration;
        let sp = item_layer_specs(&it, it.source_in + d - sec(before), canvas(s));
        sp[0].1.transform.opacity as f64
    };
    let near = |a: f64, b: f64| (a - b).abs() < 1e-5;
    let d0 = item(&s, c).duration;
    assert!(near(op(&s, 0.5), 0.5));
    assert!(near(op_end(&s, 0.5), 0.5));
    // extend by 150 frames: the intro and outro keep their timing, the middle holds
    let rate = s.sequence_rate();
    s.execute("timeline.trim", json!({"clip": c.0, "edge": "out", "delta": s.sequence_rate().tick_of(150).0})).unwrap();
    assert_eq!(item(&s, c).duration, d0 + rate.tick_of(150));
    assert!(near(op(&s, 0.5), 0.5));
    assert!(near(op(&s, 5.0), 1.0));
    assert!(near(op_end(&s, 0.5), 0.5));
    assert!(near(op_end(&s, 0.25), 0.25));
    // trim the head by 60 frames: the intro plays from the new start
    s.execute("timeline.trim", json!({"clip": c.0, "edge": "in", "delta": s.sequence_rate().tick_of(60).0})).unwrap();
    assert!(near(op(&s, 0.0), 0.0));
    assert!(near(op(&s, 0.5), 0.5));
    assert!(near(op_end(&s, 0.5), 0.5), "the outro still ends at the clip end");
    // without responsive time the head trim would have cut the fade-in
    assert!(s.execute("graphics.setResponsiveTime", json!({"clip": c.0, "intro": 7620480000000_i64})).is_err());
}

#[test]
fn rolls_at_exact_times() {
    let mut s = demo("gt-roll");
    let c = clip_of(
        &s.execute(
            "graphics.newShape",
            json!({"shape": "rectangle", "frame": {"x": 860, "y": 490, "width": 200, "height": 100}, "duration": 1016064000000_i64}),
        )
        .unwrap(),
    );
    s.execute("graphics.setRoll", json!({"clip": c.0, "mode": "roll", "startOffScreen": true, "endOffScreen": true, "preroll": 0})).unwrap();
    let (w, h) = canvas(&s);
    let top = |s: &Session, u: Tick| {
        let it = item(s, c);
        layer_bounds(&item_layer_specs(&it, it.source_in + u, (w, h))[0].1)[1]
    };
    let d = item(&s, c).duration;
    // starts with its top on the frame bottom, ends with its bottom on the frame top: travel = h + 100
    assert!((top(&s, Tick::ZERO) - h as f64).abs() < 1e-6);
    assert!((top(&s, d) - (-100.0)).abs() < 1e-6);
    assert!((top(&s, Tick(d.0 / 4)) - (h as f64 - (h as f64 + 100.0) / 4.0)).abs() < 1e-6);
    // ease in / out
    s.execute("graphics.setRoll", json!({"clip": c.0, "easeIn": 254016000000_i64, "easeOut": 254016000000_i64})).unwrap();
    let u = Tick::from_seconds_f64(0.5);
    let v = 1.0 / (d.seconds() - 1.0);
    let want = h as f64 - (h as f64 + 100.0) * v * 0.25 / 2.0;
    assert!((top(&s, u) - want).abs() < 1e-6, "{} vs {want}", top(&s, u));
    s.execute("graphics.setRoll", json!({"clip": c.0, "mode": "off"})).unwrap();
    assert!((top(&s, u) - 490.0).abs() < 1e-6);
    assert!(s.execute("graphics.setRoll", json!({"clip": c.0, "mode": "sideways"})).is_err());
}

fn title_with_missing_target() -> (Session, ClipId) {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"width": 640, "height": 360, "fps": 24})).unwrap();
    let c = clip_of(&s.execute("graphics.newText", json!({"text": "Back"})).unwrap());
    s.execute("graphics.newText", json!({"clip": c.0, "text": "Front"})).unwrap();
    s.execute("graphics.pin", json!({"clip": c.0, "layer": 0, "to": 1, "edges": ["left", "top"]})).unwrap();
    s.execute("graphics.newText", json!({"clip": c.0, "text": "Top", "position": [50, 50]})).unwrap();
    s.execute("graphics.newText", json!({"clip": c.0, "text": "Sky"})).unwrap();
    s.execute("graphics.deleteLayer", json!({"clip": c.0, "layer": 1})).unwrap();
    (s, c)
}

fn back_position(s: &mut Session, c: ClipId) -> Value {
    s.execute("graphics.list", json!({"clip": c.0})).unwrap()["layers"][0]["position"].clone()
}

#[test]
fn deleted_pin_target_stays_missing_when_another_layer_is_pinned() {
    let (mut s, c) = title_with_missing_target();
    let before = back_position(&mut s, c);
    assert_eq!(before, json!([320.0, 180.0]));
    s.execute("graphics.pin", json!({"clip": c.0, "layer": 2, "to": "frame"})).unwrap();
    assert_eq!(back_position(&mut s, c), before);
    for command in ["edit.undo", "edit.redo"] {
        s.execute(command, json!({})).unwrap();
        assert_eq!(back_position(&mut s, c), before, "{command}");
    }
}

#[test]
fn deleted_pin_target_stays_missing_in_an_exported_preset() {
    let (mut s, c) = title_with_missing_target();
    let before = back_position(&mut s, c);
    let path = tmp_dir("gt-missing-target").join("snapshot.fcgt");
    s.execute("graphics.preset.export", json!({"clip": c.0, "name": "Snapshot", "path": path})).unwrap();
    assert_eq!(back_position(&mut s, c), before);
    let copy = clip_of(&s.execute("graphics.preset.apply", json!({"preset": path})).unwrap());
    assert_eq!(back_position(&mut s, copy), before);
}

#[test]
fn pins_follow_text_growth() {
    let mut s = demo("gt-pins");
    let c = clip_of(&s.execute("graphics.newText", json!({"text": "Hi", "position": [300, 500], "fontSize": 80})).unwrap());
    s.execute("graphics.newShape", json!({"shape": "rectangle", "clip": c.0, "frame": {"x": 230, "y": 410, "width": 200, "height": 120}})).unwrap();
    s.execute("graphics.arrangeLayer", json!({"clip": c.0, "layer": 1, "to": "back"})).unwrap();
    // box (layer 0) pinned to the text (layer 1) on all edges
    s.execute("graphics.pin", json!({"clip": c.0, "layer": 0, "to": 1})).unwrap();
    let boxes = |s: &mut Session| {
        let l = s.execute("graphics.list", json!({"clip": c.0})).unwrap();
        let q = |i: usize| {
            let v: Vec<f64> =
                l["layers"][i]["quad"].as_array().unwrap().iter().flat_map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()]).collect();
            [v[0], v[1], v[4], v[5]]
        };
        (q(0), q(1))
    };
    let (b0, t0) = boxes(&mut s);
    let gap = [b0[0] - t0[0], b0[1] - t0[1], b0[2] - t0[2], b0[3] - t0[3]];
    s.execute("graphics.setText", json!({"clip": c.0, "layer": 1, "text": "Hello, responsive world"})).unwrap();
    let (b1, t1) = boxes(&mut s);
    assert!(t1[2] > t0[2] + 300.0, "the text grew");
    for k in 0..4 {
        assert!((b1[k] - t1[k] - gap[k]).abs() < 1e-3, "edge {k}: {b1:?} {t1:?} {gap:?}");
    }
    // move the text: the box follows; unpin
    s.execute("graphics.set", json!({"clip": c.0, "layer": 1, "props": {"position": [100, 300]}})).unwrap();
    let (b2, t2) = boxes(&mut s);
    assert!((b2[0] - t2[0] - gap[0]).abs() < 1e-3);
    s.execute("graphics.pin", json!({"clip": c.0, "layer": 0, "to": "none"})).unwrap();
    let list = s.execute("graphics.list", json!({"clip": c.0})).unwrap();
    assert!(list["layers"][0]["pin"].is_null());
    assert!(s.execute("graphics.pin", json!({"clip": c.0, "layer": 0, "to": 0})).is_err(), "not to itself");
}

#[test]
fn character_styles_follow_edits() {
    let mut s = demo("gt-chars");
    let c = clip_of(&s.execute("graphics.newText", json!({"text": "Hello World"})).unwrap());
    s.execute(
        "graphics.setCharStyle",
        json!({"clip": c.0, "start": 6, "end": 11, "style": {"fauxBold": true, "fill": {"rgb": "#FF0000"}, "fontSize": 140}}),
    )
    .unwrap();
    let st = s.execute("graphics.list", json!({"clip": c.0})).unwrap()["layers"][0]["styles"].clone();
    assert_eq!(st, json!([{"start": 6, "end": 11, "fauxBold": true, "fill": {"rgb": "#FF0000"}, "fontSize": 140.0}]));
    s.execute("graphics.setText", json!({"clip": c.0, "text": "Oh, Hello World"})).unwrap();
    let st = s.execute("graphics.list", json!({"clip": c.0})).unwrap()["layers"][0]["styles"].clone();
    assert_eq!((st[0]["start"].as_u64(), st[0]["end"].as_u64()), (Some(10), Some(15)));
    // the layout uses the run: the styled word is taller
    let it = item(&s, c);
    let sp = &item_layer_specs(&it, it.source_in, canvas(&s))[0].1;
    let LayerContent::Text(t) = &sp.content else { panic!() };
    let l = kition_film_render::graphic_clip::text_layout(t);
    assert!(l.glyphs.iter().filter(|g| g.run == 1).all(|g| g.size == 140.0 && g.synth_bold));
    s.execute("graphics.setCharStyle", json!({"clip": c.0, "clear": true})).unwrap();
    assert_eq!(s.execute("graphics.list", json!({"clip": c.0})).unwrap()["layers"][0]["styles"], json!([]));
    assert!(s.execute("graphics.setCharStyle", json!({"clip": c.0, "start": 3, "end": 3, "style": {"fauxBold": true}})).is_err());
    assert!(s.execute("graphics.setCharStyle", json!({"clip": c.0, "style": {"sparkle": true}})).is_err());
}

#[test]
fn upgrade_caption_to_graphic() {
    let mut s = demo("gt-caption");
    s.execute("caption.add", json!({"text": "Hello <i>there</i>", "time": 152409600000000_i64, "duration": 508032000000_i64})).unwrap();
    let caps = s.execute("caption.list", json!({})).unwrap()["tracks"][0]["captions"].clone();
    let before = caps.as_array().unwrap().len();
    let cap = caps.as_array().unwrap().iter().find(|c| c["text"] == "Hello <i>there</i>").unwrap().clone();
    let r = s.execute("graphics.upgradeCaption", json!({})).unwrap();
    assert_eq!(r["upgraded"], 1);
    let c = ClipId(r["clips"][0].as_u64().unwrap());
    assert_eq!(texts(&s, c), vec!["Hello there"]);
    let it = item(&s, c);
    assert_eq!(it.start.0, cap["start"].as_i64().unwrap());
    assert_eq!(it.end().0, cap["end"].as_i64().unwrap());
    let ex = it.effects.iter().find(|e| e.effect == "graphicText").unwrap().layer.as_ref().unwrap();
    assert_eq!((ex.runs[0].start, ex.runs[0].end, ex.runs[0].style.faux_italic), (6, 11, Some(true)));
    let after = s.execute("caption.list", json!({})).unwrap()["tracks"][0]["captions"].as_array().unwrap().len();
    assert_eq!(after, before - 1, "the caption became a graphic");
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.active_sequence().unwrap().find_item(c).is_none());
    assert_eq!(s.execute("caption.list", json!({})).unwrap()["tracks"][0]["captions"].as_array().unwrap().len(), before);
}

#[test]
fn source_graphics_share_edits() {
    let mut s = demo("gt-source");
    let c = clip_of(&s.execute("graphics.newText", json!({"text": "Shared"})).unwrap());
    let r = s.execute("graphics.upgradeToSourceGraphic", json!({"clip": c.0})).unwrap();
    let item_id = r["item"].as_u64().unwrap();
    assert!(s.execute("graphics.upgradeToSourceGraphic", json!({"clip": c.0})).is_err());
    // a second instance from the project item
    let v1 = s.active_sequence().unwrap().find_item(c).unwrap().0;
    s.execute("timeline.place", json!({"item": item_id, "track": v1.0, "time": Tick::from_seconds_f64(700.0).0})).unwrap();
    let c2 = s.active_sequence().unwrap().video_tracks.iter().flat_map(|t| &t.items).find(|i| i.item.0 == item_id && i.id != c).unwrap().id;
    assert_eq!(texts(&s, c2), vec!["Shared"]);
    s.execute("graphics.setText", json!({"clip": c2.0, "text": "Edited once"})).unwrap();
    assert_eq!(texts(&s, c), vec!["Edited once"], "the other instance follows");
    s.execute("graphics.set", json!({"clip": c.0, "props": {"fontSize": 60}})).unwrap();
    let size = |s: &Session, cl: ClipId| item(s, cl).effects.iter().find(|e| e.effect == "graphicText").unwrap().params["fontSize"].value.clone();
    assert_eq!(size(&s, c2), ParamValue::Float(60.0));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(size(&s, c2), size(&s, c), "undo restores both");
    assert_ne!(size(&s, c2), ParamValue::Float(60.0));
    // new plain graphics do not reuse the source graphic's item
    let c3 = clip_of(
        &s.execute("graphics.newText", json!({"text": "Plain", "duration": 254016000000_i64, "time": Tick::from_seconds_f64(800.0).0})).unwrap(),
    );
    assert_ne!(item(&s, c3).item.0, item_id);
}

#[test]
fn replace_fonts_in_project() {
    let mut s = demo("gt-fonts");
    let c = clip_of(&s.execute("graphics.newText", json!({"text": "Serif", "fontFamily": "Noto Serif"})).unwrap());
    s.execute("graphics.setCharStyle", json!({"clip": c.0, "start": 0, "end": 2, "style": {"fontFamily": "Noto Serif"}})).unwrap();
    let used = s.execute("graphics.fonts.used", json!({})).unwrap();
    assert!(used.as_array().unwrap().iter().any(|f| f["family"] == "Noto Serif" && f["missing"] == false), "{used}");
    let r = s.execute("file.replaceFonts", json!({"from": "Noto Serif", "to": "JetBrains Mono"})).unwrap();
    assert_eq!(r["replaced"], 2);
    let used = s.execute("graphics.fonts.used", json!({})).unwrap();
    assert!(!used.as_array().unwrap().iter().any(|f| f["family"] == "Noto Serif"));
    s.execute("edit.undo", json!({})).unwrap();
    let used = s.execute("graphics.fonts.used", json!({})).unwrap();
    assert!(used.as_array().unwrap().iter().any(|f| f["family"] == "Noto Serif"));
}

#[test]
fn caption_formats_through_the_engine() {
    let mut s = demo("gt-capfmt");
    s.execute("caption.add", json!({"text": "One", "time": 254016000000_i64, "duration": 508032000000_i64})).unwrap();
    s.execute("caption.add", json!({"text": "Two\nlines", "time": 1016064000000_i64, "duration": 254016000000_i64})).unwrap();
    let d = tmp_dir("gt-capfmt-files");
    let want = s.execute("caption.list", json!({})).unwrap()["tracks"][0]["captions"].clone();
    for ext in ["mcc", "stl", "ttml", "dfxp"] {
        let path = d.join(format!("caps.{ext}")).to_string_lossy().to_string();
        let r = s.execute("caption.export", json!({"path": path})).unwrap();
        assert_eq!(r["captions"], 2, "{ext}");
        let imp = s.execute("caption.import", json!({"path": path})).unwrap();
        assert_eq!(imp["captions"], 2, "{ext}: {imp}");
        let got = s.execute("caption.list", json!({"track": "C1"})).unwrap()["tracks"][0]["captions"].clone();
        for i in 0..2 {
            assert_eq!(got[i]["text"], want[i]["text"], "{ext}");
            assert_eq!(got[i]["in"], want[i]["in"], "{ext}");
            assert_eq!(got[i]["out"], want[i]["out"], "{ext}");
        }
    }
}

/// A copied Graphic clip pastes at the playhead as a second Graphic clip.
#[test]
fn copy_paste_duplicates_a_graphic_clip() {
    let mut s = demo("gt-paste");
    let c = clip_of(&s.execute("graphics.newText", json!({"text": "Lyric", "duration": 508032000000_i64})).unwrap());
    s.execute("timeline.select", json!({"clips": [c.0]})).unwrap();
    let v = s.execute("edit.copy", json!({})).unwrap();
    assert_eq!(v["copied"], 1, "{v}");
    s.execute("playhead.set", json!({"time": 157489920000000_i64})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    let q = s.active_sequence().unwrap();
    let pasted: Vec<&TrackItem> = q.all_tracks().flat_map(|t| t.items.iter()).filter(|i| i.id != c && i.item == item(&s, c).item).collect();
    assert_eq!(pasted.len(), 1, "one copy");
    assert!((pasted[0].start.seconds() - 620.0).abs() < 0.05, "at the playhead: {:?}", pasted[0].start);
    assert_eq!(texts(&s, pasted[0].id), vec!["Lyric".to_string()]);
}
