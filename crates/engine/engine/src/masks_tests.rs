use serde_json::json;

use crate::Session;
use kition_film_project::ClipId;
use kition_media_time::Tick;

fn demo() -> (Session, ClipId) {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    let q = s.active_sequence().unwrap();
    let it = q.video_tracks[0].items[0].clone();
    // middle of the first V1 clip (past its fade from black)
    s.set_playhead(it.start + Tick(it.duration.0 / 2));
    s.state.selection = vec![it.id];
    (s, it.id)
}

fn px(img: &kition_film_render::Image, fx: f32, fy: f32) -> [f32; 4] {
    img.get(((img.w as f32 * fx) as usize).min(img.w - 1), ((img.h as f32 * fy) as usize).min(img.h - 1))
}

fn dist(a: [f32; 4], b: [f32; 4]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)
}

#[test]
fn masked_effect_applies_only_inside_the_mask() {
    let (mut s, clip) = demo();
    let plain = s.render_program(0.25).unwrap();
    s.execute("effect.apply", json!({"effect": "invert"})).unwrap();
    let inverted = s.render_program(0.25).unwrap();
    // ellipse mask on Invert, in the left half of the frame
    let r = s.execute("mask.add", json!({"effect": "invert", "shape": "ellipse", "center": [480, 540], "size": [600, 600]})).unwrap();
    assert_eq!(r["name"], "Mask (1)");
    assert_eq!(r["mask"], 0);
    let masked = s.render_program(0.25).unwrap();
    // inside: inverted; outside: untouched
    assert!(dist(px(&masked, 0.25, 0.5), px(&inverted, 0.25, 0.5)) < 1e-4);
    assert!(dist(px(&masked, 0.8, 0.5), px(&plain, 0.8, 0.5)) < 1e-4);
    assert!(dist(px(&plain, 0.25, 0.5), px(&inverted, 0.25, 0.5)) > 0.05, "invert changes the picture");
    // inverted mask swaps the regions
    s.execute("mask.set", json!({"clip": clip.0, "effect": "invert", "mask": 0, "inverted": true})).unwrap();
    let inv = s.render_program(0.25).unwrap();
    assert!(dist(px(&inv, 0.25, 0.5), px(&plain, 0.25, 0.5)) < 1e-4);
    assert!(dist(px(&inv, 0.8, 0.5), px(&inverted, 0.8, 0.5)) < 1e-4);
    // undo ×2 → no mask
    s.undo();
    s.undo();
    let back = s.render_program(0.25).unwrap();
    assert_eq!(back.px, inverted.px);
    assert!(s.state.selected_mask.is_none(), "selection follows undo");
}

#[test]
fn opacity_mask_cuts_out_the_clip() {
    let (mut s, clip) = demo();
    // V1 only: an opacity mask leaves black outside
    s.execute("mask.add", json!({"clip": clip.0, "shape": "polygon", "center": [960, 540], "size": [960, 540]})).unwrap();
    s.execute("mask.set", json!({"feather": 0})).unwrap();
    let img = s.render_program(0.25).unwrap();
    assert!(px(&img, 0.5, 0.5)[3] > 0.99, "inside opaque");
    let corner = px(&img, 0.05, 0.05);
    assert!(corner[0] + corner[1] + corner[2] < 1e-4, "outside cut: {corner:?}");
    let list = s.execute("mask.list", json!({})).unwrap();
    let m = &list["masks"][0];
    assert_eq!(m["effectId"], "opacity");
    assert_eq!(m["path"]["vertices"].as_array().unwrap().len(), 4);
    assert_eq!(m["selected"], true);
}

#[test]
fn keyframed_mask_path_interpolates() {
    let (mut s, clip) = demo();
    let it = s.active_sequence().unwrap().find_item(clip).unwrap().1.clone();
    s.set_playhead(it.start);
    s.execute("mask.add", json!({"effect": "opacity", "shape": "polygon", "center": [400, 400], "size": [200, 200]})).unwrap();
    s.execute("effect.toggleAnimation", json!({"clip": clip.0, "effect": "opacity", "mask": 0, "param": "path"})).unwrap();
    let rate = s.active_sequence().unwrap().settings.frame_rate;
    let t1 = it.start + rate.tick_of(10);
    s.set_playhead(t1);
    s.execute("mask.translate", json!({"delta": [100, -50]})).unwrap();
    // feather keyframes too, through the generic keyframe command
    s.execute("effect.toggleAnimation", json!({"clip": clip.0, "effect": "opacity", "mask": 0, "param": "feather"})).unwrap();
    s.execute("effect.setParam", json!({"clip": clip.0, "effect": "opacity", "mask": 0, "param": "feather", "value": 30.0})).unwrap();
    let mid = it.start + rate.tick_of(5);
    let l = s.execute("mask.list", json!({"time": mid.0})).unwrap();
    let v0 = &l["masks"][0]["path"]["vertices"][0]["p"];
    assert!((v0[0].as_f64().unwrap() - 350.0).abs() < 1e-6, "{v0}");
    assert!((v0[1].as_f64().unwrap() - 275.0).abs() < 1e-6, "{v0}");
    assert_eq!(l["masks"][0]["pathKeyframes"].as_array().unwrap().len(), 2);
    let end = s.execute("mask.list", json!({"time": t1.0})).unwrap();
    assert_eq!(end["masks"][0]["feather"], 30.0);
    // vertex edit at a keyframe replaces that keyframe; handles mirror unless broken
    s.execute("mask.moveVertex", json!({"vertex": 1, "handle": "out", "delta": [0, 40]})).unwrap();
    let e = s.execute("mask.list", json!({})).unwrap();
    let v1 = &e["masks"][0]["path"]["vertices"][1];
    assert_eq!(v1["tOut"], json!([0.0, 40.0]));
    assert_eq!(v1["tIn"], json!([-0.0, -40.0]));
    assert_eq!(e["masks"][0]["pathKeyframes"].as_array().unwrap().len(), 2);
    // add / remove vertices keep all keyframes interpolable
    s.execute("mask.addVertex", json!({"after": 0, "at": [500, 220]})).unwrap();
    let a = s.execute("mask.list", json!({"time": mid.0})).unwrap();
    assert_eq!(a["masks"][0]["path"]["vertices"].as_array().unwrap().len(), 5);
    s.execute("mask.removeVertex", json!({"vertex": 1})).unwrap();
    let a = s.execute("mask.list", json!({"time": mid.0})).unwrap();
    assert_eq!(a["masks"][0]["path"]["vertices"].as_array().unwrap().len(), 4);
}

#[test]
fn adding_a_vertex_on_the_second_key_keeps_the_mask_interpolating() {
    let (mut s, clip) = demo();
    let seq = s.active_sequence().unwrap();
    let start = seq.find_item(clip).unwrap().1.start;
    let rate = seq.settings.frame_rate;
    s.set_playhead(start);
    s.execute("mask.add", json!({"shape": "rectangle", "center": [400, 400], "size": [200, 200]})).unwrap();
    s.execute("effect.toggleAnimation", json!({"clip": clip.0, "effect": "opacity", "mask": 0, "param": "path"})).unwrap();
    s.set_playhead(start + rate.tick_of(10));
    let before = s.project.clone();
    s.execute("mask.addVertex", json!({"after": 0, "at": [440, 220]})).unwrap();

    // The top edge starts at y = 300. Its midpoint should travel halfway to the new corner by frame 5.
    for (frame, x, y) in [(5, 420.0, 260.0), (0, 400.0, 300.0), (10, 440.0, 220.0)] {
        let time = start + rate.tick_of(frame);
        let list = s.execute("mask.list", json!({"clip": clip.0, "time": time.0})).unwrap();
        let mask = &list["masks"][0];
        assert_eq!(mask["pathKeyframes"].as_array().unwrap().len(), 2);
        let vertices = mask["path"]["vertices"].as_array().unwrap();
        assert_eq!(vertices.len(), 5, "the new corner is missing at frame {frame}");
        let point = &vertices[1]["p"];
        assert!((point[0].as_f64().unwrap() - x).abs() < 1e-6, "{point}");
        assert!((point[1].as_f64().unwrap() - y).abs() < 1e-6, "{point}");
    }

    let edited = s.project.clone();
    // Undo and redo keep the session's ID allocation floor. Reopening rebuilds it.
    s.undo().unwrap();
    assert!(s.project.next_id >= before.next_id);
    assert_eq!(crate::ignoring_next_id((*s.project).clone(), &before), *before);
    s.redo().unwrap();
    assert!(s.project.next_id >= edited.next_id);
    assert_eq!(crate::ignoring_next_id((*s.project).clone(), &edited), *edited);
    let bytes = kdm_model::file::encode(&s.project);
    let back = kdm_model::file::decode(&bytes).unwrap().project;
    assert_eq!(back.next_id, edited.minimum_next_id(true).unwrap());
    assert_eq!(crate::ignoring_next_id(back, &edited), *edited);
}

#[test]
fn merged_drag_is_one_undo_step_and_project_round_trips() {
    let (mut s, _) = demo();
    s.execute("effect.apply", json!({"effect": "gaussianBlur"})).unwrap();
    s.execute("mask.add", json!({"effect": "gaussianBlur", "shape": "ellipse"})).unwrap();
    let n = s.history.undo.len();
    for _ in 0..5 {
        s.execute("mask.translate", json!({"delta": [3, 1], "merge": "drag-1"})).unwrap();
    }
    assert_eq!(s.history.undo.len(), n + 1);
    s.execute("mask.set", json!({"mode": "subtract", "trackMethod": "position", "expansion": -4})).unwrap();
    let bytes = kdm_model::file::encode(&s.project);
    let back = kdm_model::file::decode(&bytes).unwrap().project;
    assert_eq!(&back, &*s.project);
    let l = s.execute("mask.list", json!({})).unwrap();
    assert_eq!(l["masks"][0]["mode"], "Subtract");
    assert_eq!(l["masks"][0]["trackMethod"], "Position");
    assert!(s.execute("mask.add", json!({"effect": "motion"})).is_err(), "Motion has no masks");
}

#[test]
fn hostile_vertex_index_and_mask_name_counters_do_not_panic() {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let mut panics = Vec::new();
    let (mut s, clip) = demo();
    s.execute("mask.add", json!({"clip":clip.0,"shape":"polygon"})).unwrap();
    let result = catch_unwind(AssertUnwindSafe(|| {
        (crate::commands::find("mask.addVertex").unwrap().run)(
            &mut s,
            &json!({"clip":clip.0,"effect":"opacity","mask":0,"after":u64::MAX,"at":[500,220]}),
        )
    }));
    if let Ok(result) = result {
        result.expect("out-of-range indices append, as ordinary large indices do");
        let list = s.execute("mask.list", json!({"clip":clip.0})).unwrap();
        assert_eq!(list["masks"][0]["path"]["vertices"].as_array().unwrap().len(), 5);
    } else {
        panics.push("untrusted insertion index");
    }
    let (mut s, clip) = demo();
    s.execute("mask.add", json!({"clip":clip.0,"shape":"polygon"})).unwrap();
    s.execute("mask.set", json!({"clip":clip.0,"effect":"opacity","mask":0,"name":format!("Mask ({})",usize::MAX)})).unwrap();
    let before = s.project.clone();
    let result =
        catch_unwind(AssertUnwindSafe(|| (crate::commands::find("mask.add").unwrap().run)(&mut s, &json!({"clip":clip.0,"shape":"polygon"}))));
    if let Ok(result) = result {
        assert!(result.is_err(), "an exhausted generated-name counter reports an error");
        assert_eq!(s.project, before, "a refused mask allocation preserves the project");
    } else {
        panics.push("exhausted generated-name counter");
    }
    assert!(panics.is_empty(), "these inputs must never panic: {panics:?}");
}

/// A path of a keyframe can be set to no points at all. No key has then an edge for a new vertex, whichever key
/// the playhead is on and wherever the vertex is to go: the call is refused and changes nothing.
#[test]
fn a_vertex_is_refused_when_any_key_of_the_mask_has_no_points() {
    for empty in [0, 10] {
        let (mut s, clip) = demo();
        let seq = s.active_sequence().unwrap();
        let (start, rate) = (seq.find_item(clip).unwrap().1.start, seq.settings.frame_rate);
        s.set_playhead(start);
        s.execute("mask.add", json!({"shape": "rectangle", "center": [400, 400], "size": [200, 200]})).unwrap();
        s.execute("effect.toggleAnimation", json!({"clip": clip.0, "effect": "opacity", "mask": 0, "param": "path"})).unwrap();
        s.set_playhead(start + rate.tick_of(10));
        s.execute("mask.translate", json!({"delta": [15, 0]})).unwrap();
        s.set_playhead(start + rate.tick_of(empty));
        s.execute("mask.set", json!({"path": {"closed": false, "vertices": []}})).unwrap();
        let before = s.project.clone();
        for at in [0, 5, 10] {
            s.set_playhead(start + rate.tick_of(at));
            for after in [0_u64, 99, u64::MAX] {
                let refused = s.execute("mask.addVertex", json!({"after": after, "at": [440, 220]})).unwrap_err().to_string();
                assert!(refused.contains("has no vertices"), "key {empty}, at {at}, after {after}: {refused}");
                assert_eq!(s.project, before);
            }
        }
    }
}

/// A closed path has three vertices or more. No call writes one with fewer. In a project that has one already,
/// a vertex is not added to the mask, at whichever key.
#[test]
fn a_closed_mask_path_keeps_three_vertices() {
    use kition_film_project::{MaskPath, ParamValue};
    let (mut s, clip) = demo();
    let (id, seq) = (s.state.active_sequence.unwrap(), s.active_sequence().unwrap());
    let (start, rate) = (seq.find_item(clip).unwrap().1.start, seq.settings.frame_rate);
    s.set_playhead(start);
    let corners = json!([[300, 300], [500, 300], [500, 500], [300, 500]]);
    s.execute("mask.add", json!({"path": corners})).unwrap();
    s.execute("effect.toggleAnimation", json!({"clip": clip.0, "effect": "opacity", "mask": 0, "param": "path"})).unwrap();
    let param = |path: &serde_json::Value| json!({"clip": clip.0, "effect": "opacity", "mask": 0, "param": "path", "value": path});
    s.execute("effect.setParam", param(&corners)).unwrap();
    let before = s.project.clone();
    for path in [json!([]), json!([[300, 300], [500, 500]]), json!({"closed": true, "vertices": [{"p": [300, 300]}, {"p": [500, 500]}]})] {
        s.execute("mask.add", json!({"clip": clip.0, "path": path})).unwrap_err();
        s.execute("mask.set", json!({"path": path, "feather": 3})).unwrap_err();
        s.execute("effect.setParam", param(&path)).unwrap_err();
        assert_eq!(s.project, before, "{path}");
    }

    s.set_playhead(start + rate.tick_of(10));
    s.execute("mask.set", json!({"path": corners})).unwrap();
    let mask = &mut std::sync::Arc::make_mut(&mut s.project).sequence_mut(id).unwrap().find_item_mut(clip).unwrap().1;
    let mask = &mut mask.effects.iter_mut().find(|e| e.effect == "opacity").unwrap().masks[0];
    assert_eq!(mask.path.keyframes.len(), 2);
    let ParamValue::Path(MaskPath { vertices, .. }) = &mut mask.path.keyframes[1].value else { panic!("a path") };
    vertices.truncate(2);
    let before = s.project.clone();
    for at in [0, 5, 10] {
        s.set_playhead(start + rate.tick_of(at));
        for after in [0, 1, 3] {
            let refused = s.execute("mask.addVertex", json!({"after": after, "at": [290, 400]})).unwrap_err().to_string();
            assert!(refused.contains("too few vertices"), "at {at}, after {after}: {refused}");
            assert_eq!(s.project, before);
        }
    }
    s.execute("mask.set", json!({"path": corners})).unwrap();
    s.execute("mask.addVertex", json!({"after": 3, "at": [290, 400]})).unwrap();
}

/// A project can hold a closed path of two vertices. A command that makes another one of it, or a new keyframe
/// with it, is refused. The rest of the mask changes.
#[test]
fn a_closed_mask_path_with_few_vertices_is_not_written_again() {
    use kition_film_project::{MaskPath, ParamValue};
    let (mut s, clip) = demo();
    let (id, seq) = (s.state.active_sequence.unwrap(), s.active_sequence().unwrap());
    let (start, rate) = (seq.find_item(clip).unwrap().1.start, seq.settings.frame_rate);
    let path = json!({"clip": clip.0, "effect": "opacity", "mask": 0, "param": "path"});
    let corners = json!([[300, 300], [500, 300], [500, 500], [300, 500]]);
    s.set_playhead(start);
    s.execute("mask.add", json!({"path": corners})).unwrap();
    s.execute("effect.toggleAnimation", path.clone()).unwrap();
    s.set_playhead(start + rate.tick_of(10));
    s.execute("mask.set", json!({"path": corners})).unwrap();
    let mask = &mut std::sync::Arc::make_mut(&mut s.project).sequence_mut(id).unwrap().find_item_mut(clip).unwrap().1;
    let mask = &mut mask.effects.iter_mut().find(|e| e.effect == "opacity").unwrap().masks[0];
    let ParamValue::Path(MaskPath { vertices, .. }) = &mut mask.path.keyframes[0].value else { panic!("a path") };
    vertices.truncate(2);

    let before = s.project.clone();
    let (whole, vertex) = (json!({"delta": [10, 0]}), json!({"vertex": 1, "delta": [10, 0]}));
    for (at, command, params) in [
        (0, "mask.translate", &whole),
        (0, "mask.moveVertex", &vertex),
        (5, "mask.translate", &whole),
        (5, "mask.moveVertex", &vertex),
        (5, "mask.toggleVertexSmooth", &json!({"vertex": 1})),
        (5, "effect.addKeyframe", &path),
    ] {
        s.set_playhead(start + rate.tick_of(at));
        let refused = s.execute(command, params.clone()).unwrap_err().to_string();
        assert!(refused.contains("at least 3 vertices"), "{command} at {at}: {refused}");
        assert_eq!(s.project, before, "{command} at {at}");
    }

    s.execute("mask.set", json!({"feather": 3})).unwrap();
    s.set_playhead(start + rate.tick_of(10));
    s.execute("mask.translate", json!({"delta": [10, 0]})).unwrap();
    s.set_playhead(start);
    s.execute("mask.set", json!({"path": corners})).unwrap();
    s.execute("mask.translate", json!({"delta": [10, 0]})).unwrap();
}

/// A mask without keyframes has one path. An open one with no vertices takes its first, and a closed one of two,
/// which an old project can have, takes the third. One vertex more does not close a path of one.
#[test]
fn a_mask_without_keyframes_takes_a_vertex_on_a_short_path() {
    use kition_film_project::{MaskPath, ParamValue};
    for (closed, has, taken) in [(false, 0, true), (false, 1, true), (true, 2, true), (true, 1, false), (true, 0, false)] {
        let (mut s, clip) = demo();
        let (id, seq) = (s.state.active_sequence.unwrap(), s.active_sequence().unwrap());
        s.set_playhead(seq.find_item(clip).unwrap().1.start);
        s.execute("mask.add", json!({"path": [[300, 300], [500, 300], [500, 500], [300, 500]]})).unwrap();
        let item = std::sync::Arc::make_mut(&mut s.project).sequence_mut(id).unwrap().find_item_mut(clip).unwrap().1;
        let mask = &mut item.effects.iter_mut().find(|e| e.effect == "opacity").unwrap().masks[0];
        let ParamValue::Path(path) = &mut mask.path.value else { panic!("a path") };
        path.vertices.truncate(has);
        path.closed = closed;
        let (path, before): (MaskPath, _) = (path.clone(), s.project.clone());

        let call = s.execute("mask.addVertex", json!({"after": has.saturating_sub(1), "at": [580, 460]}));
        assert_eq!(call.is_ok(), taken, "closed {closed}, {has} vertices: {call:?}");
        if !taken {
            assert_eq!(s.project, before, "closed {closed}, {has} vertices");
            continue;
        }
        let mask = &s.project.sequence(id).unwrap().find_item(clip).unwrap().1.effect("opacity").unwrap().masks[0];
        let now = mask.path.value.as_path().unwrap();
        assert!(mask.path.keyframes.is_empty());
        assert_eq!((now.closed, now.len(), &now.vertices[..has]), (closed, has + 1, &path.vertices[..]), "closed {closed}, {has} vertices");
    }
}

/// Two keyframes of an old project have closed paths of two vertices. Between them the mask shows a third such path,
/// and that one stays when the animation is turned off there.
#[test]
fn turning_the_animation_of_a_mask_off_keeps_the_path_of_that_moment() {
    use kition_film_project::ParamValue;
    let (mut s, clip) = demo();
    let (id, seq) = (s.state.active_sequence.unwrap(), s.active_sequence().unwrap());
    let (start, rate) = (seq.find_item(clip).unwrap().1.start, seq.settings.frame_rate);
    let animation = json!({"clip": clip.0, "effect": "opacity", "mask": 0, "param": "path"});
    s.set_playhead(start);
    s.execute("mask.add", json!({"path": [[300, 300], [500, 300], [500, 500], [300, 500]]})).unwrap();
    s.execute("effect.toggleAnimation", animation.clone()).unwrap();
    s.set_playhead(start + rate.tick_of(10));
    s.execute("mask.translate", json!({"delta": [40, 0]})).unwrap();
    let item = std::sync::Arc::make_mut(&mut s.project).sequence_mut(id).unwrap().find_item_mut(clip).unwrap().1;
    let path = &mut item.effects.iter_mut().find(|e| e.effect == "opacity").unwrap().masks[0].path;
    for key in &mut path.keyframes {
        let ParamValue::Path(path) = &mut key.value else { panic!("a path") };
        path.vertices.truncate(2);
    }
    let shown = path.value_at(path.keyframes[0].time + rate.tick_of(5));
    assert_eq!(path.keyframes.len(), 2);
    assert!(path.keyframes.iter().all(|key| key.value != shown));

    s.set_playhead(start + rate.tick_of(5));
    s.execute("effect.toggleAnimation", animation).unwrap();
    let path = &s.project.sequence(id).unwrap().find_item(clip).unwrap().1.effect("opacity").unwrap().masks[0].path;
    assert_eq!((path.keyframes.len(), &path.value), (0, &shown));
}

/// The path for when there are no keys can be such a one while the only key is an open path. A vertex is added to
/// the key, and deleted again from one that keeps three, and the other path stays as it is.
#[test]
fn a_vertex_comes_and_goes_beside_a_closed_path_with_few_vertices_that_no_key_shows() {
    use kition_film_project::ParamValue;
    for open in [1, 2, 4] {
        let (mut s, clip) = demo();
        let (id, seq) = (s.state.active_sequence.unwrap(), s.active_sequence().unwrap());
        let start = seq.find_item(clip).unwrap().1.start;
        s.set_playhead(start);
        s.execute("mask.add", json!({"path": [[300, 300], [500, 300], [500, 500], [300, 500]]})).unwrap();
        s.execute("effect.toggleAnimation", json!({"clip": clip.0, "effect": "opacity", "mask": 0, "param": "path"})).unwrap();
        let item = std::sync::Arc::make_mut(&mut s.project).sequence_mut(id).unwrap().find_item_mut(clip).unwrap().1;
        let path = &mut item.effects.iter_mut().find(|e| e.effect == "opacity").unwrap().masks[0].path;
        assert_eq!(path.keyframes.len(), 1);
        let (ParamValue::Path(still), ParamValue::Path(key)) = (&mut path.value, &mut path.keyframes[0].value) else { panic!("paths") };
        still.vertices.truncate(2);
        key.vertices.truncate(open);
        (still.closed, key.closed) = (true, false);
        let before = path.clone();
        let path_of = |s: &Session| s.active_sequence().unwrap().find_item(clip).unwrap().1.effect("opacity").unwrap().masks[0].path.clone();

        s.execute("mask.addVertex", json!({"after": open - 1, "at": [580, 460]})).unwrap();
        let added = path_of(&s);
        assert_eq!((added.keyframes[0].value.as_path().unwrap().len(), &added.value), (open + 1, &before.value), "{open} vertices");
        if open >= 3 {
            s.execute("mask.removeVertex", json!({"vertex": open})).unwrap();
            assert_eq!(path_of(&s), before, "{open} vertices");
        }
    }
}

/// Such a path stays as it is where a command only carries it: with its keyframe, its effect or its clip. A call
/// that gives one is refused.
#[test]
fn a_closed_mask_path_with_few_vertices_is_carried_as_it_is() {
    let (mut s, clip) = demo();
    let (id, seq) = (s.state.active_sequence.unwrap(), s.active_sequence().unwrap());
    let (start, rate) = (seq.find_item(clip).unwrap().1.start, seq.settings.frame_rate);
    let other = seq.video_tracks[0].items.iter().find(|it| it.id != clip).unwrap().id;
    let of_mask = |more: serde_json::Value| {
        let mut params = json!({"clip": clip.0, "effect": "opacity", "mask": 0, "param": "path"});
        params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        params
    };
    s.set_playhead(start);
    s.execute("mask.add", json!({"path": [[300, 300], [500, 300], [500, 500], [300, 500]]})).unwrap();
    s.execute("effect.toggleAnimation", of_mask(json!({}))).unwrap();
    let item = std::sync::Arc::make_mut(&mut s.project).sequence_mut(id).unwrap().find_item_mut(clip).unwrap().1;
    let opacity = item.effects.iter().position(|e| e.effect == "opacity").unwrap();
    let mask = &mut item.effects[opacity].masks[0];
    let kition_film_project::ParamValue::Path(path) = &mut mask.path.keyframes[0].value else { panic!("a path") };
    path.vertices.truncate(2);
    let (key, short) = (mask.path.keyframes[0].time, mask.path.keyframes[0].value.clone());
    let path_of = |s: &Session, clip: ClipId| {
        let item = s.project.sequence(id).unwrap().find_item(clip).unwrap().1;
        item.effect("opacity").unwrap().masks[0].path.clone()
    };
    let vertices = |path: &kition_film_project::Param| path.keyframes.iter().map(|k| k.value.as_path().unwrap().len()).collect::<Vec<_>>();

    let before = s.project.clone();
    let given = json!([[300, 300], [500, 500]]);
    let to = (key + rate.tick_of(5)).0;
    for (command, params) in [
        ("effect.setKeyframe", json!({"mediaTime": key.0, "value": given})),
        ("effect.moveKeyframe", json!({"mediaTime": key.0, "to": to, "value": given})),
        ("effect.setParam", json!({"value": given})),
    ] {
        let refused = s.execute(command, of_mask(params)).unwrap_err().to_string();
        assert!(refused.contains("at least 3 vertices"), "{command}: {refused}");
        assert_eq!(s.project, before, "{command}");
    }

    s.execute("preset.save", json!({"clip": clip.0, "name": "short mask", "effects": [opacity]})).unwrap();
    s.execute("preset.apply", json!({"preset": "short mask", "clips": [other.0]})).unwrap();
    assert_eq!(vertices(&path_of(&s, other)), [2]);
    s.execute("edit.undo", json!({})).unwrap();
    s.state.selection = vec![clip];
    s.execute("edit.copy", json!({})).unwrap();
    s.execute("edit.pasteAttributes", json!({"clips": [other.0]})).unwrap();
    assert_eq!(vertices(&path_of(&s, other)), [2]);

    s.execute("effect.moveKeyframe", of_mask(json!({"mediaTime": key.0, "to": to}))).unwrap();
    let moved = path_of(&s, clip);
    assert_eq!((moved.keyframes[0].time.0, &moved.keyframes[0].value), (to, &short));
    s.execute("effect.toggleAnimation", of_mask(json!({}))).unwrap();
    let still = path_of(&s, clip);
    assert_eq!((still.keyframes.len(), &still.value), (0, &short));
}

#[test]
fn an_empty_animated_mask_path_reports_an_error_without_panicking() {
    use kition_film_project::{MaskPath, ParamValue};
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let (mut s, clip) = demo();
    s.execute("mask.add", json!({"clip":clip.0,"shape":"polygon"})).unwrap();
    s.execute("effect.toggleAnimation", json!({"clip":clip.0,"effect":"opacity","mask":0,"param":"path"})).unwrap();
    let seq = s.state.active_sequence.unwrap();
    let p = std::sync::Arc::make_mut(&mut s.project);
    let item = p.sequence_mut(seq).unwrap().find_item_mut(clip).unwrap().1;
    let mask = &mut item.effects.iter_mut().find(|e| e.effect == "opacity").unwrap().masks[0];
    let empty = ParamValue::Path(MaskPath { vertices: vec![], closed: false });
    mask.path.value = empty.clone();
    mask.path.keyframes[0].value = empty;
    let mut later = mask.path.keyframes[0].clone();
    later.time = Tick(later.time.0 + 1);
    mask.path.keyframes.push(later);
    let before = s.project.clone();
    let result = catch_unwind(AssertUnwindSafe(|| {
        (crate::commands::find("mask.addVertex").unwrap().run)(&mut s, &json!({"clip":clip.0,"effect":"opacity","mask":0,"after":0,"at":[500,220]}))
    }));
    assert!(result.is_ok(), "a malformed animated path must never underflow or index an empty vector");
    assert!(result.unwrap().is_err());
    assert_eq!(s.project, before, "malformed geometry cannot partially mutate the project");
}

#[test]
fn a_zero_duration_clip_cannot_panic_mask_commands() {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    for command in ["mask.set", "mask.list"] {
        let (mut s, clip) = demo();
        s.execute("mask.add", json!({"clip":clip.0,"shape":"polygon"})).unwrap();
        let seq = s.state.active_sequence.unwrap();
        std::sync::Arc::make_mut(&mut s.project).sequence_mut(seq).unwrap().find_item_mut(clip).unwrap().1.duration = Tick::ZERO;
        let before = s.project.clone();
        let result = catch_unwind(AssertUnwindSafe(|| {
            (crate::commands::find(command).unwrap().run)(&mut s, &json!({"clip":clip.0,"effect":"opacity","mask":0,"name":"Mine"}))
        }));
        assert!(result.is_ok(), "{command} must not clamp with reversed bounds");
        assert!(result.unwrap().is_err(), "a clip without a frame reports an actionable error");
        assert_eq!(s.project, before);
    }
}

// ---------------------------------------------------------------- tracking

/// A 320×240 24 fps clip of a textured disc moving under a known similarity motion over a static
/// textured background.
struct Moving {
    info: kition_media_source::MediaInfo,
}

fn texture(u: f64, v: f64) -> f64 {
    let s = (u * 0.21).sin() * (v * 0.17).cos() + 0.5 * ((u + v) * 0.43).sin() + 0.35 * ((u * 0.9 - v * 0.6).sin() * (v * 0.75).cos());
    let (iu, iv) = ((u / 6.0).floor() as i64, (v / 6.0).floor() as i64);
    let mut x = (iu.wrapping_mul(73_856_093) ^ iv.wrapping_mul(19_349_663)) as u64;
    x ^= x >> 13;
    x = x.wrapping_mul(0x5bd1_e995);
    let h = (x >> 40) as f64 / (1u64 << 24) as f64;
    (0.5 + 0.22 * s + 0.12 * h).clamp(0.0, 1.0)
}

/// Ground-truth pose of the disc at frame `k`: translation, 1.5°/frame rotation, +1 %/frame scale.
fn truth(k: f64) -> kition_film_geom::Affine {
    kition_film_geom::Affine::motion(
        kition_film_geom::Vec2::new(120.0 + 3.0 * k, 110.0 + 1.2 * k),
        kition_film_geom::Vec2::new(1.0 + 0.01 * k, 1.0 + 0.01 * k),
        1.5 * k,
        kition_film_geom::Vec2::ZERO,
    )
}

impl kition_media_source::MediaSource for Moving {
    fn info(&self) -> &kition_media_source::MediaInfo {
        &self.info
    }
    fn video_frame(&self, req: kition_media_source::FrameRequest) -> kition_media_source::Result<std::sync::Arc<kition_media_frame::VideoFrame>> {
        let rate = kition_media_time::FrameRate::FPS_24;
        let k = rate.frame_at(req.time) as f64;
        let inv = truth(k).inverse().unwrap();
        let (w, h) = (320usize, 240usize);
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let mut acc = 0.0;
                for (ox, oy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    let p = kition_film_geom::Vec2::new(x as f64 + ox, y as f64 + oy);
                    let o = inv.apply(p);
                    acc += if o.length() < 70.0 { texture(o.x + 200.0, o.y + 300.0) } else { 0.25 + 0.1 * texture(p.x * 0.5 + 900.0, p.y * 0.5) };
                }
                let v = (acc / 4.0 * 255.0).round() as u8;
                px[(y * w + x) * 4..][..4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        Ok(std::sync::Arc::new(kition_media_frame::VideoFrame::rgba8(w as u32, h as u32, px)))
    }
    fn audio(&self, _start: i64, frames: usize, sample_rate: u32) -> kition_media_source::Result<kition_media_frame::AudioBuffer> {
        Ok(kition_media_frame::AudioBuffer::silence(sample_rate, 2, frames))
    }
}

fn tracking_session() -> (Session, ClipId) {
    use kition_media_source::MediaSource;
    let rate = kition_media_time::FrameRate::FPS_24;
    let g = kition_media_source::generators::GeneratorSource::new(
        kition_media_source::Generator::ColorMatte { color: [0.5, 0.5, 0.5, 1.0] },
        320,
        240,
        rate,
        rate.tick_of(48),
    );
    let info = g.info().clone();
    let mut p = kition_film_project::Project::new("track");
    let item = p.add_item(
        "moving",
        kition_film_project::Label::Iris,
        kition_film_project::ItemKind::Media(kition_film_project::MediaClip {
            media: kition_film_project::MediaRef::Generator(g.generator.clone()),
            info: info.clone(),
            interpret: Default::default(),
            mark_in: None,
            mark_out: None,
            markers: vec![],
            offline: false,
            proxy: None,
            identity: None,
        }),
        None,
    );
    let seq =
        p.new_sequence("s", kition_film_project::SequenceSettings { width: 320, height: 240, frame_rate: rate, ..Default::default() }, 1, 0, None);
    let ti = p
        .make_track_item(
            item,
            kition_film_project::TrackKind::Video,
            Tick::ZERO,
            kition_media_time::TimeRange::new(Tick::ZERO, rate.tick_of(48)),
            rate,
        )
        .unwrap();
    let clip = ti.id;
    p.sequence_mut(seq).unwrap().video_tracks[0].items.push(ti);
    let mut s = Session { project: std::sync::Arc::new(p), ..Default::default() };
    s.state.active_sequence = Some(seq);
    s.state.selection = vec![clip];
    s.media.insert(item, std::sync::Arc::new(Moving { info }));
    (s, clip)
}

#[test]
fn pending_mask_tracking_does_not_edit_a_reopened_project() {
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};
    let root = crate::media_test_util::tmp_dir("mask-project-context");
    let project = root.join("saved.kfilm");
    let (mut s, _) = tracking_session();
    let rate = kition_media_time::FrameRate::FPS_24;
    s.set_playhead(rate.tick_of(10));
    let center = truth(10.0).apply(kition_film_geom::Vec2::ZERO);
    s.execute("mask.add", json!({"effect": "opacity", "shape": "ellipse", "center": [center.x, center.y], "size": [90, 90]})).unwrap();
    s.execute("file.saveAs", json!({"path": project.to_string_lossy()})).unwrap();
    let started = s.execute("mask.track", json!({"direction": "forward", "frames": 3})).unwrap();
    let job = s.jobs.iter().find(|job| json!(job.id) == started["job"]).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !job.progress.finished.load(Ordering::Relaxed) || job.result.lock().unwrap().is_none() {
        assert!(Instant::now() < deadline, "mask tracking did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(job.result.lock().unwrap().as_ref().unwrap().is_ok());
    assert_eq!(s.mask_jobs[0].keys.lock().unwrap().len(), 4, "real tracker produced the start and three tracked paths");
    s.execute("file.open", json!({"path": project.to_string_lossy()})).unwrap();
    // The procedural fixture keeps NaN auto-position sentinels; their PartialEq is false even
    // against themselves. Encoding preserves those sentinels and compares all saved content.
    let before = kdm_model::file::encode(&s.project);
    let history = s.history.undo.len();
    s.poll_persistence();
    assert!(kdm_model::file::encode(&s.project) == before, "old paths cannot edit a newly opened project, even with identical IDs");
    assert_eq!(s.history.undo.len(), history);
    assert!(s.mask_jobs.is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn n27_pending_tracking_cannot_write_into_a_mask_that_reused_its_index() {
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};
    let (mut s, clip) = tracking_session();
    let center = truth(0.0).apply(kition_film_geom::Vec2::ZERO);
    s.execute("mask.add", json!({"effect": "opacity", "shape": "ellipse", "center": [center.x, center.y], "size": [90, 90]})).unwrap();
    s.execute("mask.add", json!({"effect": "opacity", "shape": "rectangle", "center": [200, 100], "size": [30, 40]})).unwrap();
    let started = s.execute("mask.track", json!({"clip": clip.0, "effect": "opacity", "mask": 0, "direction": "forward", "frames": 3})).unwrap();
    let job = s.jobs.iter().find(|job| json!(job.id) == started["job"]).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !job.progress.finished.load(Ordering::Relaxed) || job.result.lock().unwrap().is_none() {
        assert!(Instant::now() < deadline, "mask tracking did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(job.result.lock().unwrap().as_ref().unwrap().is_ok());
    assert_eq!(s.mask_jobs[0].keys.lock().unwrap().len(), 4);
    s.execute("mask.remove", json!({"clip": clip.0, "effect": "opacity", "mask": 0})).unwrap();
    let before = s.execute("mask.list", json!({})).unwrap();
    assert_eq!(before["masks"].as_array().unwrap().len(), 1);
    let history = s.history.undo.len();
    s.poll_persistence();
    assert_eq!(s.execute("mask.list", json!({})).unwrap(), before, "removing the tracked mask must not redirect its paths into the next mask");
    assert_eq!(s.history.undo.len(), history);
    assert!(s.mask_jobs.is_empty());
}

/// A closed path of two vertices with handles has a picture inside it to track. What is tracked is on the keyframes
/// when the job says that it is done.
#[test]
fn a_closed_mask_path_of_two_vertices_is_tracked() {
    let (mut s, clip) = tracking_session();
    let rate = kition_media_time::FrameRate::FPS_24;
    s.set_playhead(rate.tick_of(10));
    let c = truth(10.0).apply(kition_film_geom::Vec2::ZERO);
    s.execute("mask.add", json!({"effect": "opacity", "shape": "ellipse", "center": [c.x, c.y], "size": [90, 90]})).unwrap();
    let id = s.state.active_sequence.unwrap();
    let item = std::sync::Arc::make_mut(&mut s.project).sequence_mut(id).unwrap().find_item_mut(clip).unwrap().1;
    let mask = &mut item.effects.iter_mut().find(|e| e.effect == "opacity").unwrap().masks[0];
    let kition_film_project::ParamValue::Path(path) = &mut mask.path.value else { panic!("a path") };
    // Nearly the same circle from its top and its bottom: each handle is two thirds of its height.
    path.vertices = [path.vertices[0], path.vertices[2]].to_vec();
    for vertex in &mut path.vertices {
        (vertex.t_in, vertex.t_out) = (vertex.t_in * 2.4, vertex.t_out * 2.4);
    }

    let tracked = s.execute("mask.track", json!({"direction": "forward", "frames": 1, "wait": true})).unwrap();
    assert!(tracked["status"]["finished"] == true && tracked["status"]["result"]["error"].is_null(), "{tracked}");
    let mask = &s.project.sequence(id).unwrap().find_item(clip).unwrap().1.effect("opacity").unwrap().masks[0];
    let keys: Vec<_> = mask.path.keyframes.iter().map(|k| (k.time, k.value.as_path().unwrap().len())).collect();
    assert_eq!(keys, [(rate.tick_of(10), 2), (rate.tick_of(11), 2)]);
}

#[test]
fn tracking_follows_known_motion_forward_and_backward() {
    let (mut s, _) = tracking_session();
    let rate = kition_media_time::FrameRate::FPS_24;
    s.set_playhead(rate.tick_of(10));
    // a circle of radius 45 inside the disc at frame 10
    let c = truth(10.0).apply(kition_film_geom::Vec2::ZERO);
    s.execute("mask.add", json!({"effect": "opacity", "shape": "ellipse", "center": [c.x, c.y], "size": [90, 90]})).unwrap();
    let path0 = s.execute("mask.list", json!({})).unwrap()["masks"][0]["path"].clone();
    let p0 = crate::masks::path_from_json(&path0).unwrap();
    // object coordinates of the mask vertices (they ride on the disc)
    let inv10 = truth(10.0).inverse().unwrap();
    let obj: Vec<kition_film_geom::Vec2> = p0.vertices.iter().map(|v| inv10.apply(v.p)).collect();
    let r = s.execute("mask.track", json!({"direction": "forward", "frames": 12, "wait": true})).unwrap();
    assert_eq!(r["frames"], 12, "{r}");
    assert!(s.mask_jobs.is_empty());
    let r = s.execute("mask.track", json!({"direction": "backward", "frames": 8, "wait": true, "method": "positionScaleRotation"})).unwrap();
    assert_eq!(r["frames"], 8);
    let l = s.execute("mask.list", json!({})).unwrap();
    let keys: Vec<i64> = l["masks"][0]["pathKeyframes"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
    assert_eq!(keys.len(), 21, "frames 2..=22: {keys:?}");
    let mut worst = 0.0f64;
    for f in [2i64, 6, 10, 14, 18, 22] {
        let t = rate.tick_of(f);
        let m = s.execute("mask.list", json!({"time": t.0})).unwrap();
        let path = crate::masks::path_from_json(&m["masks"][0]["path"]).unwrap();
        for (v, o) in path.vertices.iter().zip(&obj) {
            worst = worst.max((v.p - truth(f as f64).apply(*o)).length());
        }
    }
    eprintln!("mask tracking: max vertex error {worst:.3} px over -8..+12 frames");
    assert!(worst < 1.5, "max vertex error {worst} px");
    // the two tracking runs are two undo steps
    let h = s.execute("history.list", json!({})).unwrap();
    let undo: Vec<&str> = h["undo"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
    assert_eq!(&undo[undo.len() - 2..], ["Track Mask", "Track Mask"], "{undo:?}");
}

#[test]
fn tracking_runs_in_the_background_and_can_be_cancelled() {
    let (mut s, _) = tracking_session();
    let c = truth(0.0).apply(kition_film_geom::Vec2::ZERO);
    s.execute("mask.add", json!({"effect": "opacity", "shape": "ellipse", "center": [c.x, c.y], "size": [90, 90]})).unwrap();
    let r = s.execute("mask.track", json!({"direction": "forward"})).unwrap();
    let job = r["job"].as_u64().unwrap();
    assert_eq!(r["frames"], 47);
    assert!(s.execute("mask.track", json!({})).is_err(), "one job per mask");
    s.execute("job.cancel", json!({"job": job})).unwrap();
    let t0 = std::time::Instant::now();
    while !s.mask_jobs.is_empty() && t0.elapsed().as_secs() < 60 {
        s.poll_persistence();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(s.mask_jobs.is_empty());
    let jobs = s.execute("job.list", json!({})).unwrap();
    let j = jobs.as_array().unwrap().iter().find(|j| j["id"] == job).unwrap().clone();
    assert_eq!(j["finished"], true);
    let n = s.execute("mask.list", json!({})).unwrap()["masks"][0]["pathKeyframes"].as_array().unwrap().len();
    assert!(n < 48, "stopped early ({n} keyframes)");
    assert!(s.execute("mask.track", json!({"direction": "backward"})).is_err(), "nothing before the first frame");
}

/// A background tracking job's keyframes are written by `poll_persistence`, outside any
/// command: they are replicated there (one step for the whole job), so undoing the next,
/// unrelated command keeps them.
#[test]
fn background_tracking_survives_the_next_commands_undo() {
    let (mut s, _) = tracking_session();
    let c = truth(0.0).apply(kition_film_geom::Vec2::ZERO);
    s.execute("mask.add", json!({"effect": "opacity", "shape": "ellipse", "center": [c.x, c.y], "size": [90, 90]})).unwrap();
    assert!(s.kdm().is_some(), "KDM-state-backed");
    s.execute("mask.track", json!({"direction": "forward", "frames": 12})).unwrap();
    let t0 = std::time::Instant::now();
    while !s.mask_jobs.is_empty() && t0.elapsed().as_secs() < 60 {
        s.poll_persistence();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let keys = |s: &mut Session| s.execute("mask.list", json!({})).unwrap()["masks"][0]["pathKeyframes"].as_array().map_or(0, Vec::len);
    let tracked = keys(&mut s);
    assert!(tracked > 1, "tracked ({tracked} keyframes)");
    s.execute("timeline.setTrack", json!({"track": "V1", "name": "Zed"})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(keys(&mut s), tracked, "the next command's undo keeps the tracked path");
    s.execute("edit.undo", json!({})).unwrap();
    assert!(keys(&mut s) < tracked, "its own undo takes it back");
}

/// `mask.add` takes frame pixels, so a mask lands where it is asked for even when
/// Motion moves and scales the clip; `mask.list` answers the same frame pixels.
#[test]
fn masks_are_placed_in_frame_pixels() {
    let (mut s, clip) = demo();
    let seq = s.active_sequence().unwrap().settings.clone();
    let (fw, fh) = (seq.width as f64, seq.height as f64);
    // the clip at half size, its centre a quarter of the way into the frame
    let (cx, cy) = (fw * 0.25, fh * 0.25);
    s.execute("effect.setParam", json!({"clip": clip.0, "effect": "motion", "param": "scale", "value": 0.5})).unwrap();
    s.execute("effect.setParam", json!({"clip": clip.0, "effect": "motion", "param": "position", "value": [cx, cy]})).unwrap();
    s.execute("mask.add", json!({"clip": clip.0, "shape": "polygon", "center": [cx, cy], "size": [fw * 0.1, fh * 0.1]})).unwrap();
    s.execute("mask.set", json!({"feather": 0})).unwrap();
    let img = s.render_program(0.25).unwrap();
    assert!(px(&img, 0.25, 0.25)[3] > 0.99, "the mask's centre shows the clip: {:?}", px(&img, 0.25, 0.25));
    let off = px(&img, 0.15, 0.15);
    assert!(off[0] + off[1] + off[2] < 1e-4, "outside the frame-pixel mask the clip is cut: {off:?}");
    let list = s.execute("mask.list", json!({})).unwrap();
    let vs = list["masks"][0]["path"]["vertices"].as_array().unwrap();
    let (mx, my) = vs.iter().fold((0.0, 0.0), |(x, y), v| (x + v["p"][0].as_f64().unwrap() / 4.0, y + v["p"][1].as_f64().unwrap() / 4.0));
    assert!((mx - cx).abs() < 1e-6 && (my - cy).abs() < 1e-6, "mask.list answers frame pixels: ({mx}, {my})");
    // moving a vertex and the mask is in frame pixels too
    s.execute("mask.translate", json!({"delta": [10, 20]})).unwrap();
    s.execute("mask.moveVertex", json!({"vertex": 0, "to": [cx - 100.0, cy - 100.0]})).unwrap();
    let list = s.execute("mask.list", json!({})).unwrap();
    let v0 = &list["masks"][0]["path"]["vertices"][0]["p"];
    assert!((v0[0].as_f64().unwrap() - (cx - 100.0)).abs() < 1e-6 && (v0[1].as_f64().unwrap() - (cy - 100.0)).abs() < 1e-6, "{v0}");
    let v2 = &list["masks"][0]["path"]["vertices"][2]["p"];
    assert!(
        (v2[0].as_f64().unwrap() - (cx + fw * 0.05 + 10.0)).abs() < 1e-6 && (v2[1].as_f64().unwrap() - (cy + fh * 0.05 + 20.0)).abs() < 1e-6,
        "{v2}"
    );
}

fn check_curved_mask_edge(after: usize, existing_key: bool) {
    use kition_film_geom::Vec2;
    use kition_film_project::mask::cubic;

    let (mut s, clip) = demo();
    let seq = s.active_sequence().unwrap();
    let start = seq.find_item(clip).unwrap().1.start;
    let edit = start + seq.settings.frame_rate.tick_of(10);
    s.set_playhead(start);
    s.execute("mask.add", json!({"shape": "ellipse", "center": [400, 400], "size": [200, 200]})).unwrap();
    s.execute("effect.toggleAnimation", json!({"clip": clip.0, "effect": "opacity", "mask": 0, "param": "path"})).unwrap();
    let path_at = |s: &mut Session, time: Tick| {
        let list = s.execute("mask.list", json!({"clip": clip.0, "time": time.0})).unwrap();
        crate::masks::path_from_json(&list["masks"][0]["path"]).unwrap()
    };
    let original = path_at(&mut s, start);
    s.set_playhead(edit);
    if existing_key {
        s.execute("mask.translate", json!({"delta": [15, 0]})).unwrap();
    }
    let x = if after == 0 { 460.0 } else { 340.0 };
    s.execute("mask.addVertex", json!({"after": after, "at": [x, 290]})).unwrap();
    let edited = path_at(&mut s, edit);
    assert_eq!(edited.len(), 5);
    let corner = edited.vertices[after + 1];
    assert!(corner.is_corner() && (corner.p - Vec2::new(x, 290.0)).length() < 1e-6);

    // The two halves trace the same cubic at the untouched key. Check both handles and the midpoint.
    let split = path_at(&mut s, start).segments();
    assert_eq!(split.len(), 5);
    let [a, b, c, d] = original.segments()[after];
    for (half, [p, q, r, s]) in split[after..=after + 1].iter().copied().enumerate() {
        for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let want = cubic(a, b, c, d, (half as f64 + t) * 0.5);
            let got = cubic(p, q, r, s, t);
            assert!((got - want).length() < 1e-6, "earlier curve changed after vertex {after}: {got:?} != {want:?}");
        }
    }
    s.undo().unwrap();
    assert_eq!(path_at(&mut s, start), original);
    s.redo().unwrap();
    assert_eq!(path_at(&mut s, start).segments(), split);
    assert_eq!(path_at(&mut s, edit), edited);
}

/// A vertex that is added and deleted again leaves the outline of the other keys as it was, and the
/// path the mask has without keys. The handles beside it stayed half as long, and that path lost another
/// vertex.
#[test]
fn a_mask_vertex_that_is_deleted_again_leaves_the_handles_as_they_were() {
    for after in [0, 3] {
        let (mut s, clip) = demo();
        let seq = s.active_sequence().unwrap();
        let start = seq.find_item(clip).unwrap().1.start;
        let later = start + seq.settings.frame_rate.tick_of(10);
        s.set_playhead(start);
        s.execute("mask.add", json!({"shape": "ellipse", "center": [400, 400], "size": [200, 200]})).unwrap();
        s.execute("effect.toggleAnimation", json!({"clip": clip.0, "effect": "opacity", "mask": 0, "param": "path"})).unwrap();
        let paths = |s: &Session| {
            let mask = &s.active_sequence().unwrap().find_item(clip).unwrap().1.effects.iter().find(|e| e.effect == "opacity").unwrap().masks[0];
            (mask.path_at(start), mask.path.value.as_path().unwrap().clone())
        };
        let before = paths(&s);
        s.set_playhead(later);
        s.execute("mask.addVertex", json!({"after": after, "at": [460, 290]})).unwrap();
        assert_eq!((paths(&s).0.len(), paths(&s).1.len()), (5, 5));
        s.execute("mask.removeVertex", json!({"vertex": after + 1})).unwrap();
        let now = paths(&s);
        for (now, before) in [(now.0, before.0), (now.1, before.1)] {
            assert_eq!(now.len(), before.len());
            for (now, before) in now.vertices.iter().zip(&before.vertices) {
                for (now, before) in [(now.p, before.p), (now.t_in, before.t_in), (now.t_out, before.t_out)] {
                    assert!((now - before).length() < 1e-6, "after {after}: {now:?}, not {before:?}");
                }
            }
        }
    }
}

/// A key with another number of vertices, and the path without keys, take an added vertex too, and lose
/// it again: their outline stays all the while.
#[test]
fn a_mask_vertex_that_is_deleted_again_leaves_the_keys_with_other_vertices() {
    use kition_film_geom::Vec2;

    let (mut s, clip) = demo();
    let seq = s.active_sequence().unwrap();
    let (start, rate) = (seq.find_item(clip).unwrap().1.start, seq.settings.frame_rate);
    s.set_playhead(start);
    s.execute("mask.add", json!({"shape": "ellipse", "center": [400, 400], "size": [200, 200]})).unwrap();
    s.execute("effect.toggleAnimation", json!({"clip": clip.0, "effect": "opacity", "mask": 0, "param": "path"})).unwrap();
    s.set_playhead(start + rate.tick_of(10));
    s.execute("mask.translate", json!({"delta": [15, 0]})).unwrap();
    // The first key and the path without keys have two vertices more than the second key, as in a file
    // another program wrote.
    let id = s.state.active_sequence.unwrap();
    let corner = |x: f64, y: f64| kition_film_project::mask::MaskVertex::corner(Vec2::new(x, y));
    let sequence = std::sync::Arc::make_mut(&mut s.project).sequence_mut(id).unwrap();
    let mask = &mut sequence.find_item_mut(clip).unwrap().1.effects.iter_mut().find(|e| e.effect == "opacity").unwrap().masks[0];
    let mut more = mask.path.keyframes[0].value.as_path().unwrap().clone();
    more.vertices.extend([corner(300.0, 300.0), corner(310.0, 300.0)]);
    let more = kition_film_project::ParamValue::Path(more);
    (mask.path.value, mask.path.keyframes[0].value) = (more.clone(), more.clone());
    let paths = |s: &Session| {
        let mask = &s.active_sequence().unwrap().find_item(clip).unwrap().1.effects.iter().find(|e| e.effect == "opacity").unwrap().masks[0];
        let keys: Vec<_> = mask.path.keyframes.iter().map(|k| k.value.clone()).collect();
        (mask.path.value.clone(), keys)
    };
    s.execute("mask.addVertex", json!({"after": 0, "at": [460, 290]})).unwrap();
    let (still, keys) = paths(&s);
    assert_eq!([&still, &keys[0], &keys[1]].map(|path| path.as_path().unwrap().len()), [7, 7, 5]);
    s.execute("mask.removeVertex", json!({"vertex": 1})).unwrap();
    let (still, keys) = paths(&s);
    for path in [&still, &keys[0]] {
        let (path, more) = (path.as_path().unwrap(), more.as_path().unwrap());
        assert_eq!(path.len(), more.len());
        for (now, before) in path.vertices.iter().zip(&more.vertices) {
            for (now, before) in [(now.p, before.p), (now.t_in, before.t_in), (now.t_out, before.t_out)] {
                assert!((now - before).length() < 1e-6, "{now:?}, not {before:?}");
            }
        }
    }
    assert_eq!(keys[1].as_path().unwrap().len(), 4);
    // The first vertex after that is one of their own: only the key it is deleted on loses it.
    s.execute("mask.addVertex", json!({"after": 0, "at": [460, 290]})).unwrap();
    s.execute("mask.removeVertex", json!({"vertex": 2})).unwrap();
    let (still, keys) = paths(&s);
    assert_eq!([&still, &keys[0], &keys[1]].map(|path| path.as_path().unwrap().len()), [7, 7, 4]);
}

/// The same with straight edges, which a corner splits: every key gets its own vertices back, and the
/// shape between two keys is the one it was.
#[test]
fn a_mask_vertex_that_is_deleted_again_leaves_the_keys_with_straight_edges() {
    use kition_film_geom::Vec2;

    let (mut s, clip) = demo();
    let seq = s.active_sequence().unwrap();
    let (start, rate) = (seq.find_item(clip).unwrap().1.start, seq.settings.frame_rate);
    s.set_playhead(start);
    s.execute("mask.add", json!({"shape": "rect", "center": [400, 400], "size": [200, 200]})).unwrap();
    s.execute("effect.toggleAnimation", json!({"clip": clip.0, "effect": "opacity", "mask": 0, "param": "path"})).unwrap();
    s.set_playhead(start + rate.tick_of(10));
    s.execute("mask.translate", json!({"delta": [15, 0]})).unwrap();
    // The second key has a vertex more, as in a file another program wrote.
    let id = s.state.active_sequence.unwrap();
    let sequence = std::sync::Arc::make_mut(&mut s.project).sequence_mut(id).unwrap();
    let mask = &mut sequence.find_item_mut(clip).unwrap().1.effects.iter_mut().find(|e| e.effect == "opacity").unwrap().masks[0];
    let mut more = mask.path.keyframes[1].value.as_path().unwrap().clone();
    more.vertices.push(kition_film_project::mask::MaskVertex::corner(Vec2::new(280.0, 390.0)));
    mask.path.keyframes[1].value = kition_film_project::ParamValue::Path(more);
    let paths = |s: &Session| {
        let mask = &s.active_sequence().unwrap().find_item(clip).unwrap().1.effects.iter().find(|e| e.effect == "opacity").unwrap().masks[0];
        let keys = mask.path.keyframes.iter().map(|k| k.value.as_path().unwrap().clone());
        let (from, to) = (mask.path.keyframes[0].time, mask.path.keyframes[1].time);
        keys.chain([mask.path_at(from + kition_media_time::Tick((to - from).0 / 2))]).collect::<Vec<_>>()
    };
    let before = paths(&s);
    for at in [0, 10] {
        s.set_playhead(start + rate.tick_of(at));
        s.execute("mask.addVertex", json!({"after": 0, "at": [400, 280]})).unwrap();
        assert_eq!(paths(&s)[..2].iter().map(|path| path.len()).collect::<Vec<_>>(), [5, 6], "at {at}");
        s.execute("mask.removeVertex", json!({"vertex": 1})).unwrap();
        assert_eq!(paths(&s), before, "at {at}");
    }
}

/// Two keys that move from one to the other lose the vertex together or keep it together: with
/// different numbers of vertices the first shape would hold until the second.
#[test]
fn a_mask_vertex_that_is_deleted_again_leaves_the_motion_between_other_keys() {
    use kition_film_geom::Vec2;
    use kition_film_project::mask::{MaskPath, MaskVertex};

    // On the third key the first vertex is a quarter of the edge along, or off the edge.
    for (x, y, counts) in [(350.0, 300.0, [3, 4, 4]), (350.0, 250.0, [3, 5, 5])] {
        let (mut s, clip) = demo();
        let seq = s.active_sequence().unwrap();
        let (start, rate) = (seq.find_item(clip).unwrap().1.start, seq.settings.frame_rate);
        s.set_playhead(start);
        s.execute("mask.add", json!({"shape": "rect", "center": [400, 400], "size": [200, 200]})).unwrap();
        s.execute("effect.toggleAnimation", json!({"clip": clip.0, "effect": "opacity", "mask": 0, "param": "path"})).unwrap();
        for at in [10, 20] {
            s.set_playhead(start + rate.tick_of(at));
            s.execute("mask.translate", json!({"delta": [15, 0]})).unwrap();
        }
        let id = s.state.active_sequence.unwrap();
        let sequence = std::sync::Arc::make_mut(&mut s.project).sequence_mut(id).unwrap();
        let mask = &mut sequence.find_item_mut(clip).unwrap().1.effects.iter_mut().find(|e| e.effect == "opacity").unwrap().masks[0];
        for (key, right, first) in [(1, 0.0, Vec2::new(400.0, 300.0)), (2, 100.0, Vec2::new(x + 100.0, y))] {
            let corners = [Vec2::new(300.0 + right, 300.0), first, Vec2::new(500.0 + right, 300.0), Vec2::new(500.0 + right, 500.0)];
            let vertices = corners.into_iter().chain([Vec2::new(300.0 + right, 500.0)]).map(MaskVertex::corner).collect();
            mask.path.keyframes[key].value = kition_film_project::ParamValue::Path(MaskPath { vertices, closed: true });
        }
        s.set_playhead(start);
        s.execute("mask.removeVertex", json!({"vertex": 1})).unwrap();
        let mask = &s.active_sequence().unwrap().find_item(clip).unwrap().1.effects.iter().find(|e| e.effect == "opacity").unwrap().masks[0];
        let found: Vec<_> = mask.path.keyframes.iter().map(|k| k.value.as_path().unwrap().len()).collect();
        assert_eq!(found, counts);
        let (from, to) = (mask.path.keyframes[1].time, mask.path.keyframes[2].time);
        let between = mask.path_at(from + kition_media_time::Tick((to - from).0 / 2)).vertices[0].p.x;
        assert!((between - 350.0).abs() < 1.0, "it moves: {between}");
    }
}

/// A corner without handles splits an edge too, when its neighbours' handles lead straight to it:
/// deleting it leaves the outline as it was.
#[test]
fn a_mask_vertex_that_is_deleted_again_on_the_middle_of_an_edge_leaves_the_outline() {
    use kition_film_geom::Vec2;
    use kition_film_project::mask::{MaskPath, MaskVertex, cubic};

    let vertex = |p: (f64, f64), t_in: (f64, f64), t_out: (f64, f64)| MaskVertex {
        p: Vec2::new(p.0, p.1),
        t_in: Vec2::new(t_in.0, t_in.1),
        t_out: Vec2::new(t_out.0, t_out.1),
    };
    let vertices = vec![
        vertex((0.0, 0.0), (0.0, 0.0), (50.0, 50.0)),
        MaskVertex::corner(Vec2::new(50.0, 75.0)),
        vertex((100.0, 0.0), (-50.0, 50.0), (0.0, 0.0)),
        MaskVertex::corner(Vec2::new(100.0, 200.0)),
        MaskVertex::corner(Vec2::new(0.0, 200.0)),
    ];
    let mut path = MaskPath { vertices, closed: true };
    let before = path.segments();
    crate::masks::join_mask_edge(&mut path, 1);
    let after = path.segments();
    assert_eq!((before.len(), after.len()), (5, 4));
    assert_eq!(after[1..], before[2..], "the other edges");
    let [a, b, c, d] = after[0];
    for (half, [p, q, r, s]) in before[..2].iter().copied().enumerate() {
        for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let (was, is) = (cubic(p, q, r, s, t), cubic(a, b, c, d, (half as f64 + t) * 0.5));
            assert!((is - was).length() < 1e-9, "the outline moved: {is:?} != {was:?}");
        }
    }
}

#[test]
fn curved_mask_edge_when_creating_the_second_key() {
    check_curved_mask_edge(0, false);
}

#[test]
fn curved_mask_edge_closing_the_path_at_an_existing_key() {
    check_curved_mask_edge(3, true);
}

#[test]
fn a_vertex_on_a_later_key_leaves_the_shape_between_a_straight_and_a_curved_key() {
    use kition_film_project::mask::cubic;

    let (mut s, clip) = demo();
    let seq = s.active_sequence().unwrap();
    let start = seq.find_item(clip).unwrap().1.start;
    let rate = seq.settings.frame_rate;
    s.set_playhead(start);
    s.execute("mask.add", json!({"shape": "rectangle", "center": [400, 400], "size": [200, 200]})).unwrap();
    s.execute("effect.toggleAnimation", json!({"clip": clip.0, "effect": "opacity", "mask": 0, "param": "path"})).unwrap();
    // the top edge is straight on the first key and bent on the second
    s.set_playhead(start + rate.tick_of(10));
    s.execute("mask.moveVertex", json!({"vertex": 0, "handle": "out", "delta": [0, 100], "breakHandles": true})).unwrap();
    s.execute("mask.moveVertex", json!({"vertex": 1, "handle": "in", "delta": [0, 100], "breakHandles": true})).unwrap();
    let path_at = |s: &mut Session, frame: i64| {
        let time = start + rate.tick_of(frame);
        let list = s.execute("mask.list", json!({"clip": clip.0, "time": time.0})).unwrap();
        crate::masks::path_from_json(&list["masks"][0]["path"]).unwrap()
    };
    let before: Vec<_> = (0..=10).map(|f| path_at(&mut s, f)).collect();

    s.set_playhead(start + rate.tick_of(20));
    s.execute("mask.addVertex", json!({"after": 0, "at": [400, 250]})).unwrap();
    assert!(path_at(&mut s, 20).vertices[1].is_corner());
    for (frame, before) in (0..=10).zip(&before) {
        let [a, b, c, d] = before.segments()[0];
        let split = path_at(&mut s, frame).segments();
        assert_eq!(split.len(), 5, "frame {frame}");
        for (half, [p, q, r, s]) in split[..2].iter().copied().enumerate() {
            for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let want = cubic(a, b, c, d, (half as f64 + t) * 0.5);
                let got = cubic(p, q, r, s, t);
                assert!((got - want).length() < 1e-6, "the outline moved at frame {frame}: {got:?} != {want:?}");
            }
        }
    }
}
