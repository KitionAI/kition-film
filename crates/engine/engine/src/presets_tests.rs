use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use serde_json::json;

use crate::presets::{KeyframeMode, retime};
use crate::{Services, Session};
use kition_film_project::{ClipId, ParamValue, TrackItem};
use kition_media_time::{TICKS_PER_SECOND, Tick};

fn demo() -> (Session, Vec<ClipId>) {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    let q = s.active_sequence().unwrap();
    let clips: Vec<ClipId> = q.video_tracks[0].items.iter().map(|i| i.id).collect();
    (s, clips)
}

fn item(s: &Session, c: ClipId) -> TrackItem {
    s.active_sequence().unwrap().find_item(c).unwrap().1.clone()
}

fn secs(x: f64) -> Tick {
    Tick((x * TICKS_PER_SECOND as f64).round() as i64)
}

fn media_len(it: &TrackItem) -> Tick {
    Tick((it.duration.0 as f64 * it.speed.abs()).round() as i64)
}

#[test]
fn preset_playback_clock_follows_the_first_or_last_second() {
    let (s, clips) = demo();
    for (name, param, from, to, at_end) in [
        ("Fade In", "opacity", 0.0, 1.0, false),
        ("Fade Out", "opacity", 1.0, 0.0, true),
        ("Blur In", "blurriness", 60.0, 0.0, false),
        ("Blur Out", "blurriness", 0.0, 60.0, true),
        ("Mosaic In", "horizontal", 8.0, 400.0, false),
        ("Mosaic In", "vertical", 5.0, 225.0, false),
    ] {
        let preset = s.presets.find(name).unwrap();
        for reverse in [true, false] {
            for speed in [1.0, 0.5, 2.0] {
                let mut clip = item(&s, clips[0]);
                clip.start = secs(3.0);
                clip.source_in = secs(2.0);
                clip.duration = secs(4.0);
                clip.speed = speed;
                clip.reverse = reverse;
                let fx = crate::presets::instantiate(&preset, &clip, (1920, 1080));
                let p = fx[0].param(param).unwrap();
                assert_eq!(p.keyframes.len(), 2);
                assert!(p.keyframes[0].time < p.keyframes[1].time);
                let begin = if at_end { 3.0 } else { 0.0 };
                for t in [0.0_f64, 0.5, 1.0, 2.0, 3.0, 3.5, 3.75] {
                    let expected = from + (to - from) * (t - begin).clamp(0.0, 1.0);
                    let shown = p.f64_at(clip.effect_time_at(clip.start + secs(t)));
                    assert!((shown - expected).abs() < 1e-7, "{name} {param} at {t}s, {speed}x, reverse {reverse}: {shown} vs {expected}");
                }
            }
        }
    }
}

#[test]
fn preset_playback_clock_keeps_a_short_clip_inside_the_same_envelope() {
    let (s, clips) = demo();
    let mut clip = item(&s, clips[0]);
    clip.source_in = Tick::ZERO;
    clip.duration = secs(0.5);
    clip.speed = 2.0;
    for reverse in [false, true] {
        clip.reverse = reverse;
        for (name, at_start, midway) in [("Fade In", 0.0, 0.25), ("Fade Out", 0.5, 0.25)] {
            let preset = s.presets.find(name).unwrap();
            let fx = crate::presets::instantiate(&preset, &clip, (1920, 1080));
            let opacity = fx[0].param("opacity").unwrap();
            for (offset, expected) in [(0.0, at_start), (0.25, midway)] {
                let shown = opacity.f64_at(clip.effect_time_at(clip.start + secs(offset)));
                assert!((shown - expected).abs() < 1e-8, "{name}, {offset}s, reverse {reverse}: {shown}");
            }
        }
    }
}

#[test]
fn preset_playback_clock_uses_each_selected_clip_and_undoes_the_batch() {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 1, "audio": 0})).unwrap();
    let matte = s.execute("item.newColorMatte", json!({"color": {"rgb": "#FF0000"}, "width": 64, "height": 36, "duration": secs(6.0)})).unwrap();
    let [a, b] = [0.0, 6.0].map(|at| {
        let placed = s.execute("timeline.place", json!({"item": matte["item"], "track": "V1", "time": secs(at)})).unwrap();
        ClipId(placed["clips"][0].as_u64().unwrap())
    });
    s.execute("clip.speedDuration", json!({"clips": [a.0], "speed": 2.0, "reverse": true})).unwrap();
    s.execute("clip.speedDuration", json!({"clips": [b.0], "speed": 0.5, "ripple": true})).unwrap();
    let before = [a, b].map(|id| item(&s, id).effect("opacity").unwrap().clone());
    let result = s.execute("preset.apply", json!({"clips": [a.0, b.0], "preset": "Fade In"})).unwrap();
    assert_eq!(result["applied"], 2);
    for id in [a, b] {
        let clip = item(&s, id);
        let opacity = clip.effect("opacity").unwrap();
        let shown = opacity.f64_at("opacity", clip.effect_time_at(clip.start + secs(0.5)));
        assert!((shown - 0.5).abs() < 1e-8, "{id:?}: {shown}");
        let red = |t| s.render_program_at(1.0, clip.start + secs(t)).unwrap().get(32, 18)[0];
        assert!(red(0.0) < 0.01 && red(1.0) > 0.99);
    }
    s.undo();
    assert_eq!([a, b].map(|id| item(&s, id).effect("opacity").unwrap().clone()), before);
}

#[test]
fn preset_playback_clock_leaves_a_saved_preset_with_the_same_name_in_media_time() {
    let (mut s, clips) = demo();
    let (a, b) = (clips[0], clips[1]);
    s.execute("preset.apply", json!({"clips": [a.0], "preset": "Fade In"})).unwrap();
    let opacity = item(&s, a).effects.iter().position(|effect| effect.effect == "opacity").unwrap();
    s.execute("preset.save", json!({"clip": a.0, "effects": [opacity], "name": "Fade In", "keyframes": "anchorIn"})).unwrap();
    s.execute("clip.speedDuration", json!({"clips": [b.0], "speed": 2.0, "reverse": true})).unwrap();
    s.execute("preset.apply", json!({"clips": [b.0], "preset": "Fade In"})).unwrap();
    let clip = item(&s, b);
    let keys = &clip.effect("opacity").unwrap().param("opacity").unwrap().keyframes;
    assert_eq!(keys.iter().map(|k| k.time).collect::<Vec<_>>(), [clip.source_in, clip.source_in + secs(1.0)]);
    assert_eq!(keys[0].value, ParamValue::Float(0.0));
    assert_eq!(keys[1].value, ParamValue::Float(1.0));
}

/// Save a keyframed blur from clip A, apply with each keyframe mode to clip B (another length).
#[test]
fn keyframe_modes_retime_onto_the_target() {
    let (mut s, clips) = demo();
    let (a, b) = (clips[0], clips[2]);
    let ia = item(&s, a);
    s.state.selection = vec![a];
    s.execute("effect.apply", json!({"effect": "gaussianBlur"})).unwrap();
    // keyframes 0.5 s after the in point (20) and 1 s before the out point (0)
    let k1 = ia.start + secs(0.5);
    let k2 = ia.end() - secs(1.0);
    s.set_playhead(k1);
    let k1 = s.playhead();
    s.execute("effect.toggleAnimation", json!({"clip": a.0, "effect": "gaussianBlur", "param": "blurriness", "time": k1.0})).unwrap();
    s.execute("effect.setParam", json!({"clip": a.0, "effect": "gaussianBlur", "param": "blurriness", "value": 20.0, "time": k1.0})).unwrap();
    s.execute("effect.setParam", json!({"clip": a.0, "effect": "gaussianBlur", "param": "blurriness", "value": 0.0, "time": k2.0})).unwrap();
    let ib = item(&s, b);
    assert_ne!(media_len(&ia), media_len(&ib), "the demo clips differ in length");
    let la = media_len(&ia);
    let lb = media_len(&ib);
    for (mode, key) in [(KeyframeMode::AnchorToIn, "anchorIn"), (KeyframeMode::AnchorToOut, "anchorOut"), (KeyframeMode::Scale, "scale")] {
        let name = format!("blur-{key}");
        let bi = item(&s, a).effects.iter().position(|e| e.effect == "gaussianBlur").unwrap();
        s.execute("preset.save", json!({"clip": a.0, "name": name, "keyframes": key, "effects": [bi]})).unwrap();
        let before = item(&s, b).effects.len();
        s.execute("preset.apply", json!({"preset": name, "clips": [b.0]})).unwrap();
        let it = item(&s, b);
        assert_eq!(it.effects.len(), before + 1);
        let e = it.effects.iter().rfind(|e| e.effect == "gaussianBlur").unwrap();
        // standard effects go before the intrinsic ones
        assert!(it.effects.iter().position(|x| x.effect == "gaussianBlur").unwrap() < it.effects.iter().position(|x| x.effect == "motion").unwrap());
        let p = e.param("blurriness").unwrap();
        assert_eq!(
            p.keyframes.len(),
            2,
            "{:?} src {:?}",
            p.keyframes.iter().map(|k| (k.time, k.value.clone())).collect::<Vec<_>>(),
            item(&s, a)
                .effects
                .iter()
                .find(|e| e.effect == "gaussianBlur")
                .unwrap()
                .param("blurriness")
                .unwrap()
                .keyframes
                .iter()
                .map(|k| k.time)
                .collect::<Vec<_>>()
        );
        let rel1 = ia.source_time_at(k1) - ia.source_in;
        let rel2 = ia.source_time_at(k2) - ia.source_in;
        let (e1, e2) = match mode {
            KeyframeMode::AnchorToIn => (ib.source_in + rel1, ib.source_in + rel2),
            KeyframeMode::AnchorToOut => (ib.source_in + lb - (la - rel1), ib.source_in + lb - (la - rel2)),
            KeyframeMode::Scale => (
                ib.source_in + Tick((rel1.0 as i128 * lb.0 as i128 / la.0 as i128) as i64),
                ib.source_in + Tick((rel2.0 as i128 * lb.0 as i128 / la.0 as i128) as i64),
            ),
        };
        assert_eq!(p.keyframes[0].time, e1, "{key}");
        assert_eq!(p.keyframes[1].time, e2, "{key}");
        assert_eq!(p.keyframes[0].value, ParamValue::Float(20.0));
        assert_eq!(retime(rel1, mode, la, &ib), e1);
        s.undo();
        assert_eq!(item(&s, b).effects.len(), before, "apply is one undo step");
    }
}

#[test]
fn save_without_keyframes_keeps_the_value_at_the_playhead() {
    let (mut s, clips) = demo();
    let a = clips[0];
    let ia = item(&s, a);
    s.state.selection = vec![a];
    s.execute("effect.apply", json!({"effect": "gaussianBlur"})).unwrap();
    s.set_playhead(ia.start);
    s.execute("effect.toggleAnimation", json!({"clip": a.0, "effect": "gaussianBlur", "param": "blurriness", "time": ia.start.0})).unwrap();
    s.execute("effect.setParam", json!({"clip": a.0, "effect": "gaussianBlur", "param": "blurriness", "value": 40.0, "time": ia.start.0})).unwrap();
    s.execute(
        "effect.setParam",
        json!({"clip": a.0, "effect": "gaussianBlur", "param": "blurriness", "value": 0.0, "time": (ia.start + secs(2.0)).0}),
    )
    .unwrap();
    s.set_playhead(ia.start + secs(1.0));
    let bi = item(&s, a).effects.iter().position(|e| e.effect == "gaussianBlur").unwrap();
    s.execute("preset.save", json!({"name": "half blur", "keyframes": "none", "effects": [bi]})).unwrap();
    let l = s.execute("preset.list", json!({})).unwrap();
    let p = l["presets"].as_array().unwrap().iter().find(|p| p["name"] == "half blur").unwrap().clone();
    assert_eq!(p["animated"], false);
    s.execute("preset.apply", json!({"preset": "half blur", "clips": [clips[1].0]})).unwrap();
    let e = item(&s, clips[1]).effects.into_iter().find(|e| e.effect == "gaussianBlur").unwrap();
    let v = e.param("blurriness").unwrap();
    assert!(!v.is_animated());
    let ParamValue::Float(x) = v.value else { panic!() };
    assert!((x - 20.0).abs() < 1.0, "value at the playhead: {x}");
}

#[test]
fn presets_with_masks_and_intrinsics_round_trip_through_files() {
    let (mut s, clips) = demo();
    let a = clips[0];
    s.state.selection = vec![a];
    s.execute("effect.apply", json!({"effect": "blackWhite"})).unwrap();
    s.execute("mask.add", json!({"effect": "blackWhite", "shape": "ellipse", "center": [960, 540], "size": [800, 400]})).unwrap();
    s.execute("effect.setParam", json!({"clip": a.0, "effect": "opacity", "param": "opacity", "value": 0.5})).unwrap();
    let ia = item(&s, a);
    let bw = ia.effects.iter().position(|e| e.effect == "blackWhite").unwrap();
    let op = ia.effects.iter().position(|e| e.effect == "opacity").unwrap();
    s.execute("preset.save", json!({"name": "masked bw", "effects": [bw, op], "description": "test"})).unwrap();
    let dir = std::env::temp_dir().join(format!("kition-film-presets-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("p.json").to_string_lossy().to_string();
    let r = s.execute("preset.export", json!({"path": path, "names": ["masked bw", "Fade In"]})).unwrap();
    assert_eq!(r["count"], 2);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("kition-film.effect-presets"));
    // a fresh session imports and applies it
    let (mut s2, clips2) = demo();
    s2.execute("preset.import", json!({"path": path})).unwrap();
    let names: Vec<String> = s2.execute("preset.list", json!({})).unwrap()["presets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap().to_string())
        .collect();
    assert!(names.contains(&"masked bw".to_string()));
    s2.execute("preset.apply", json!({"preset": "masked bw", "clips": [clips2[1].0]})).unwrap();
    let it = item(&s2, clips2[1]);
    let e = it.effects.iter().find(|e| e.effect == "blackWhite").unwrap();
    assert_eq!(e.masks.len(), 1);
    assert_eq!(it.effects.iter().filter(|e| e.effect == "opacity").count(), 1, "intrinsic replaced, not duplicated");
    assert_eq!(it.effect("opacity").unwrap().param("opacity").unwrap().value, ParamValue::Float(0.5));
    // garbage is rejected
    std::fs::write(dir.join("bad.json"), b"{\"format\":\"something\",\"version\":1,\"presets\":[]}").unwrap();
    assert!(s2.execute("preset.import", json!({"path": dir.join("bad.json").to_string_lossy()})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn builtins_apply_and_user_presets_persist() {
    let (mut s, clips) = demo();
    let l = s.execute("preset.list", json!({})).unwrap();
    let all = l["presets"].as_array().unwrap();
    assert!(all.len() >= 8);
    assert!(all.iter().all(|p| p["builtin"] == true));
    for p in all {
        let name = p["name"].as_str().unwrap();
        s.execute("preset.apply", json!({"preset": name, "clips": [clips[0].0]})).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    // Fade Out anchors to the out point
    let it = item(&s, clips[0]);
    let op = it.effect("opacity").unwrap().param("opacity").unwrap();
    assert_eq!(op.keyframes.last().unwrap().time, it.source_in + media_len(&it));
    assert!(s.execute("preset.delete", json!({"name": "Fade In"})).is_err(), "built-ins stay");
    // persistence through the data directory
    let dir = std::env::temp_dir().join(format!("kition-film-presets-lib-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    s.presets.set_dir(&dir);
    s.state.selection = vec![clips[1]];
    s.execute("effect.apply", json!({"effect": "invert"})).unwrap();
    s.execute("preset.save", json!({"name": "Mine"})).unwrap();
    s.execute("preset.rename", json!({"name": "Mine", "to": "Mine 2"})).unwrap();
    let mut lib = crate::presets::PresetLibrary::default();
    lib.set_dir(&dir);
    assert_eq!(lib.user.len(), 1);
    assert_eq!(lib.user[0].name, "Mine 2");
    s.execute("preset.delete", json!({"name": "Mine 2"})).unwrap();
    let mut lib = crate::presets::PresetLibrary::default();
    lib.set_dir(&dir);
    assert!(lib.user.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mask_geometry_scales_to_the_target_frame_size() {
    let (s, clips) = demo();
    let it = item(&s, clips[0]);
    let p = crate::presets::builtin_presets().into_iter().find(|p| p.name == "Spotlight").unwrap();
    let fx = crate::presets::instantiate(&p, &it, (960, 540));
    let m = &fx[0].masks[0];
    let path = m.path_at(it.source_in);
    let c = path.centroid();
    assert!((c.x - 480.0).abs() < 1e-6 && (c.y - 270.0).abs() < 1e-6, "{c:?}");
    assert_eq!(m.feather.value, ParamValue::Float(80.0));
}

/// A host without a filesystem (the web): files exist only through `Services`.
#[derive(Default)]
struct MemFs(Mutex<BTreeMap<String, Vec<u8>>>);

impl Services for MemFs {
    fn read_file(&self, path: &str) -> std::io::Result<Vec<u8>> {
        self.0.lock().unwrap().get(path).cloned().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, path.to_string()))
    }
    fn write_file(&self, path: &str, data: &[u8]) -> std::io::Result<()> {
        self.0.lock().unwrap().insert(path.into(), data.to_vec());
        Ok(())
    }
}

/// Export and import go through the host's services, not `std::fs` (which traps on the web).
#[test]
fn export_and_import_go_through_host_services() {
    let fs = Arc::new(MemFs::default());
    let mut s = Session::new(fs.clone());
    let path = "/exports/owned-preset.prfpset";
    let r = s.execute("preset.export", json!({"path": path, "names": ["Fade In"]})).unwrap();
    assert_eq!(r["count"], 1);
    let bytes = fs.read_file(path).unwrap();
    assert!(String::from_utf8_lossy(&bytes).contains("kition-film.effect-presets"));
    // a second session on the same host imports it from there
    let mut s2 = Session::new(fs);
    let r = s2.execute("preset.import", json!({"path": path})).unwrap();
    assert_eq!(r["imported"], json!(["Fade In"]));
    assert_eq!(s2.presets.user.len(), 1);
    assert!(s2.execute("preset.import", json!({"path": "/exports/missing.prfpset"})).is_err());
}
