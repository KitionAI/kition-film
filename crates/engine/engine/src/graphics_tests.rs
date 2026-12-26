use serde_json::json;

use crate::Session;
use kition_film_project::graphic::{LayerContent, eval_layer, layer_indices};
use kition_film_project::{ClipId, ItemKind};
use kition_media_time::Tick;

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

fn layers(s: &Session, clip: ClipId) -> Vec<kition_film_project::graphic::LayerSpec> {
    let q = s.active_sequence().unwrap();
    let (_, it) = q.find_item(clip).unwrap();
    layer_indices(&it.effects).into_iter().filter_map(|i| eval_layer(&it.effects[i], Tick::ZERO, (q.settings.width, q.settings.height))).collect()
}

fn text_of(l: &kition_film_project::graphic::LayerSpec) -> String {
    match &l.content {
        LayerContent::Text(t) => t.text.clone(),
        _ => panic!("not text"),
    }
}

#[test]
fn graphic_duration_does_not_set_its_timeline_position() {
    for command in ["graphics.newText", "graphics.newShape"] {
        for playhead_frame in [0, 72] {
            for seconds in [1, 2] {
                let mut s = Session::default();
                s.execute("sequence.new", json!({"name": "Placement", "fps": 24, "width": 128, "height": 128, "video": 1, "audio": 1})).unwrap();
                s.execute("playhead.set", json!({"frame": playhead_frame})).unwrap();
                let start = s.playhead();
                let r = s.execute(command, json!({"duration": i64::from(seconds) * 254_016_000_000})).unwrap();
                let clip = ClipId(r["clip"].as_u64().unwrap());
                let q = s.active_sequence().unwrap();
                let (_, it) = q.find_item(clip).unwrap();
                assert_eq!(it.start, start, "{command}, duration {seconds}, playhead {playhead_frame}");
                assert_eq!(it.duration, Tick::from_seconds_f64(f64::from(seconds)));
                s.execute("edit.undo", json!({})).unwrap();
                assert!(s.active_sequence().unwrap().find_item(clip).is_none());
                s.execute("edit.redo", json!({})).unwrap();
                assert_eq!(s.active_sequence().unwrap().find_item(clip).unwrap().1.start, start);
            }
        }
    }
}

#[test]
fn graphic_duration_keeps_explicit_time_frame_and_timecode_placement() {
    for command in ["graphics.newText", "graphics.newShape"] {
        for mut params in [json!({"time": 0}), json!({"time": 0}), json!({"timecode": "00:00:00:00"})] {
            let mut s = Session::default();
            s.execute("sequence.new", json!({"name": "Placement", "fps": 24, "width": 128, "height": 128, "video": 1, "audio": 1})).unwrap();
            s.execute("playhead.set", json!({"frame": 72})).unwrap();
            params["duration"] = json!(508032000000_i64);
            let r = s.execute(command, params).unwrap();
            let clip = ClipId(r["clip"].as_u64().unwrap());
            let (_, it) = s.active_sequence().unwrap().find_item(clip).unwrap();
            assert_eq!(it.start, Tick::ZERO, "{command}");
            assert_eq!(it.duration, Tick::from_seconds_f64(2.0));
        }
    }
}

#[test]
fn new_text_makes_a_graphic_clip_above_the_footage() {
    let mut s = demo();
    let t = s.playhead();
    let r = s.execute("graphics.newText", json!({"text": "Hello", "position": [200, 300]})).unwrap();
    let clip = ClipId(r["clip"].as_u64().unwrap());
    let q = s.active_sequence().unwrap();
    let (tid, it) = q.find_item(clip).unwrap();
    let track_index = q.video_tracks.iter().position(|tr| tr.id == tid).unwrap();
    let below_busy = q.video_tracks[..track_index].iter().any(|tr| tr.item_at(t).is_some());
    assert!(below_busy || track_index == 0, "placed above the clip under the playhead");
    assert_eq!(it.name, "Hello");
    assert!(matches!(s.project.item(it.item).unwrap().kind, ItemKind::Graphic { .. }));
    assert_eq!(it.duration, q.settings.frame_rate.snap_nearest(Tick::from_seconds_f64(5.0)));
    assert!(!it.has_standard_effects(), "layers are not fx");
    assert_eq!(s.state.selection, vec![clip]);
    let ls = layers(&s, clip);
    assert_eq!(ls.len(), 1);
    assert_eq!(text_of(&ls[0]), "Hello");
    assert_eq!((ls[0].transform.position.x, ls[0].transform.position.y), (200.0, 300.0));

    // a second text layer in the same clip, then a shape
    let r2 = s.execute("graphics.newText", json!({"text": "World", "clip": clip.0})).unwrap();
    assert_eq!(r2["layer"], 1);
    s.execute("graphics.newShape", json!({"shape": "ellipse", "clip": clip.0, "frame": {"x": 910, "y": 515, "width": 100, "height": 50}})).unwrap();
    assert_eq!(layers(&s, clip).len(), 3);
    let list = s.execute("graphics.list", json!({"clip": clip.0})).unwrap();
    assert_eq!(list["layers"][2]["kind"], "Ellipse");
    assert_eq!(list["layers"][1]["name"], "World");

    // undo removes the shape layer again
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(layers(&s, clip).len(), 2);
}

#[test]
fn typing_coalesces_into_one_undo_step_and_props_set() {
    let mut s = demo();
    let r = s.execute("graphics.newText", json!({"text": ""})).unwrap();
    let clip = ClipId(r["clip"].as_u64().unwrap());
    let before = s.history.undo.len();
    for (i, t) in ["T", "Ti", "Tit", "Titl", "Title"].iter().enumerate() {
        s.execute("graphics.setText", json!({"clip": clip.0, "layer": 0, "text": t, "merge": i > 0})).unwrap();
    }
    assert_eq!(s.history.undo.len(), before + 1, "one undo step for the typing session");
    assert_eq!(text_of(&layers(&s, clip)[0]), "Title");
    s.execute("graphics.set", json!({"clip": clip.0, "props": {"fontStyle": "Bold", "fontSize": 140, "align": "center", "fillColor": {"rgb": "#FFCC00"}, "stroke": true, "caps": "smallCaps"}})).unwrap();
    let l = &layers(&s, clip)[0];
    let LayerContent::Text(t) = &l.content else { panic!() };
    assert_eq!((t.style.as_str(), t.size, t.align, t.caps), ("Bold", 140.0, 1, 2));
    assert_eq!(l.appearance.strokes.len(), 1);
    assert!((l.appearance.fill.unwrap()[1] - 0.8).abs() < 0.01);
    assert!(s.execute("graphics.set", json!({"clip": clip.0, "props": {"nope": 1}})).is_err());
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(text_of(&layers(&s, clip)[0]), "");
}

/// Typing folds every keystroke into the session's first Edit Text step (push, then pop the
/// new step again): each keystroke is replicated into that step, so redo brings back the whole
/// text, not just the first keystroke the KDM state had recorded.
#[test]
fn typing_redoes_every_keystroke_through_the_kdm_state() {
    let mut s = demo();
    let r = s.execute("graphics.newText", json!({"text": ""})).unwrap();
    let clip = ClipId(r["clip"].as_u64().unwrap());
    for (i, t) in ["T", "Ti", "Tit", "Titl", "Title"].iter().enumerate() {
        s.execute("graphics.setText", json!({"clip": clip.0, "layer": 0, "text": t, "merge": i > 0})).unwrap();
    }
    assert!(s.kdm().is_some(), "KDM-state-backed");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(text_of(&layers(&s, clip)[0]), "");
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(text_of(&layers(&s, clip)[0]), "Title", "redo returns every keystroke");
    // and an unrelated edit's undo keeps it
    s.execute("timeline.setTrack", json!({"track": "V3", "name": "Zed"})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(text_of(&layers(&s, clip)[0]), "Title");
}

#[test]
fn align_and_distribute_layers() {
    let mut s = demo();
    let (w, h) = {
        let q = s.active_sequence().unwrap();
        (q.settings.width as f64, q.settings.height as f64)
    };
    let r = s.execute("graphics.newShape", json!({"shape": "rectangle", "frame": {"x": 250, "y": 170, "width": 100, "height": 60}})).unwrap();
    let clip = r["clip"].as_u64().unwrap();
    s.execute("graphics.newShape", json!({"shape": "rectangle", "clip": clip, "frame": {"x": 480, "y": 380, "width": 40, "height": 40}})).unwrap();
    s.execute("graphics.newShape", json!({"shape": "rectangle", "clip": clip, "frame": {"x": 1480, "y": 880, "width": 40, "height": 40}})).unwrap();
    s.execute("graphics.align", json!({"clip": clip, "layers": [0], "horizontal": "left"})).unwrap();
    s.execute("graphics.align", json!({"clip": clip, "layers": [0], "vertical": "bottom"})).unwrap();
    let l = layers(&s, ClipId(clip));
    assert!((l[0].transform.position.x - 50.0).abs() < 1e-6, "left edge on the frame edge");
    assert!((l[0].transform.position.y - (h - 30.0)).abs() < 1e-6);
    s.execute("graphics.align", json!({"clip": clip, "layers": [1, 2], "vertical": "center", "to": "selection"})).unwrap();
    let l = layers(&s, ClipId(clip));
    assert!((l[1].transform.position.y - l[2].transform.position.y).abs() < 1e-6);
    s.execute("graphics.distribute", json!({"clip": clip, "layers": [0, 1, 2], "axis": "horizontal"})).unwrap();
    let l = layers(&s, ClipId(clip));
    let xs: Vec<f64> = l.iter().map(|x| x.transform.position.x).collect();
    assert!(((xs[1] - xs[0]) - (xs[2] - xs[1])).abs() < 1e-6, "{xs:?}");
    let _ = w;
}

#[test]
fn graphic_renders_in_the_program_and_survives_save() {
    let mut s = demo();
    let r = s.execute("graphics.newText", json!({"text": "BIG", "fontSize": 300, "position": [100, 500]})).unwrap();
    let clip = r["clip"].as_u64().unwrap();
    s.execute("graphics.set", json!({"clip": clip, "props": {"fillColor": {"rgb": "#FF0000"}}})).unwrap();
    let img = s.render_program(0.25).unwrap();
    let red = img.px.chunks(4).filter(|p| p[0] > 0.9 && p[1] < 0.05 && p[2] < 0.05).count();
    assert!(red > 200, "red text in the program: {red}");
    let dir = std::env::temp_dir().join(format!("fc-gfx-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("g.kfilm");
    s.execute("file.saveAs", json!({"path": path.to_string_lossy()})).unwrap();
    let mut s2 = Session::default();
    s2.execute("file.open", json!({"path": path.to_string_lossy()})).unwrap();
    assert_eq!(s2.project.items, s.project.items, "graphic clips round-trip");
    let _ = std::fs::remove_dir_all(&dir);
    let fonts = s.execute("font.list", json!({"system": false})).unwrap();
    assert!(fonts.as_array().unwrap().iter().any(|f| f["fontFamily"] == "Inter"));
}

/// `file.export` of an interchange format wrote a title out of the document without saying so:
/// the command's report names every graphic clip a format cannot carry.
#[test]
fn interchange_export_reports_the_title_it_cannot_carry() {
    let d = std::env::temp_dir().join(format!("fc-title-report-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let mut s = demo();
    let r = s.execute("graphics.newText", json!({"text": "Opening line", "time": 0, "duration": 508032000000_i64})).unwrap();
    let clip = ClipId(r["clip"].as_u64().unwrap());
    let (track, it) = s.active_sequence().unwrap().find_item(clip).map(|(t, i)| (t, i.clone())).unwrap();
    let frame = s.sequence_rate().frame_at(it.start);
    let want = format!("graphic clip \"{}\" at frame {frame}", it.name);
    for format in ["xml", "fcpxml", "otio", "aaf"] {
        let path = d.join(format!("cut.{format}")).to_string_lossy().to_string();
        let r = s.execute("file.export", json!({"format": format, "path": path})).unwrap();
        let named = r["report"].as_array().unwrap().iter().filter(|l| l.as_str().is_some_and(|l| l.starts_with(&want))).count();
        assert_eq!(named, 1, "{format}: {}", r["report"]);
    }
    // an EDL holds one video track: the report names the title when its track is the one written
    let q = s.active_sequence().unwrap();
    assert_ne!(q.video_tracks[0].id, track, "the title sits above the footage");
    let path = d.join("cut.edl").to_string_lossy().to_string();
    let r = s.execute("file.export", json!({"format": "edl", "path": path})).unwrap();
    assert!(r["report"].to_string().contains("one video track"), "{}", r["report"]);
    let _ = std::fs::remove_dir_all(&d);
}

fn quad_box(s: &mut Session, clip: u64, layer: usize) -> [f64; 4] {
    let l = s.execute("graphics.list", json!({"clip": clip})).unwrap();
    let q = l["layers"][layer]["quad"].as_array().unwrap().clone();
    let xs: Vec<f64> = q.iter().map(|p| p[0].as_f64().unwrap()).collect();
    let ys: Vec<f64> = q.iter().map(|p| p[1].as_f64().unwrap()).collect();
    [
        xs.iter().copied().fold(f64::MAX, f64::min),
        ys.iter().copied().fold(f64::MAX, f64::min),
        xs.iter().copied().fold(f64::MIN, f64::max),
        ys.iter().copied().fold(f64::MIN, f64::max),
    ]
}

fn three_shapes(s: &mut Session) -> u64 {
    let r = s.execute("graphics.newRectangle", json!({"frame": {"x": 250, "y": 170, "width": 100, "height": 60}})).unwrap();
    let clip = r["clip"].as_u64().unwrap();
    s.execute("graphics.newEllipse", json!({"clip": clip, "frame": {"x": 480, "y": 380, "width": 40, "height": 40}})).unwrap();
    s.execute("graphics.newPolygon", json!({"clip": clip, "frame": {"x": 1460, "y": 860, "width": 80, "height": 80}, "sides": 5})).unwrap();
    clip
}

#[test]
fn new_layer_menu_items_make_shapes_and_vertical_text() {
    let mut s = demo();
    let clip = three_shapes(&mut s);
    let list = s.execute("graphics.list", json!({"clip": clip})).unwrap();
    let kinds: Vec<&str> = list["layers"].as_array().unwrap().iter().map(|l| l["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["Rectangle", "Ellipse", "Polygon"]);
    let l = layers(&s, ClipId(clip));
    let LayerContent::Shape(p) = &l[2].content else { panic!() };
    assert_eq!(p.sides, 5, "sides set");
    // the polygon (with its side count) is one undo step
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(layers(&s, ClipId(clip)).len(), 2);
    // vertical text: taller than wide
    let r = s.execute("graphics.newVerticalText", json!({"text": "TALL", "newClip": true})).unwrap();
    let v = r["clip"].as_u64().unwrap();
    let LayerContent::Text(t) = &layers(&s, ClipId(v))[0].content else { panic!() };
    assert!(t.vertical);
    let b = quad_box(&mut s, v, 0);
    assert!(b[3] - b[1] > 2.5 * (b[2] - b[0]), "vertical text is tall: {b:?}");
    // the menu has the New Layer entries and no generic "Shape"
    let ids: Vec<&str> = crate::command_specs().iter().filter(|c| c.menu == ["Graphics and Titles", "New Layer"]).map(|c| c.id).collect();
    assert_eq!(
        ids,
        [
            "graphics.newText",
            "graphics.newVerticalText",
            "graphics.newRectangle",
            "graphics.newEllipse",
            "graphics.newPolygon",
            "graphics.newFromFile"
        ]
    );
}

#[test]
fn align_menu_commands_frame_group_and_selection() {
    let mut s = demo();
    let (w, h) = {
        let q = s.active_sequence().unwrap();
        (q.settings.width as f64, q.settings.height as f64)
    };
    let clip = three_shapes(&mut s);
    // one layer: align to the video frame
    s.execute("graphics.selectLayer", json!({"clip": clip, "layers": [0]})).unwrap();
    assert!(s.execute("graphics.alignGroup.left", json!({})).is_err(), "group align needs two layers");
    s.execute("graphics.alignFrame.right", json!({})).unwrap();
    let b = quad_box(&mut s, clip, 0);
    assert!((b[2] - w).abs() < 1e-6, "{b:?}");
    s.execute("graphics.alignFrame.vcenter", json!({})).unwrap();
    let b = quad_box(&mut s, clip, 0);
    assert!(((b[1] + b[3]) / 2.0 - h / 2.0).abs() < 1e-6);
    // group: the union moves, relative positions kept
    s.execute("graphics.selectLayer", json!({"clip": clip, "layers": [1, 2]})).unwrap();
    let (b1, b2) = (quad_box(&mut s, clip, 1), quad_box(&mut s, clip, 2));
    s.execute("graphics.alignGroup.top", json!({})).unwrap();
    let (c1, c2) = (quad_box(&mut s, clip, 1), quad_box(&mut s, clip, 2));
    assert!(c1[1].abs() < 1e-6, "topmost layer on the frame top: {c1:?}");
    assert!(((c2[1] - c1[1]) - (b2[1] - b1[1])).abs() < 1e-6, "relative offset kept");
    // each frame-aligned: both on the left edge individually
    s.execute("graphics.alignFrame.left", json!({})).unwrap();
    assert!(quad_box(&mut s, clip, 1)[0].abs() < 1e-6 && quad_box(&mut s, clip, 2)[0].abs() < 1e-6);
    // to selection: bottoms meet the lowest bottom
    s.execute("graphics.selectLayer", json!({"clip": clip, "layers": [0, 1, 2]})).unwrap();
    let lowest = (0..3).map(|i| quad_box(&mut s, clip, i)[3]).fold(f64::MIN, f64::max);
    s.execute("graphics.alignSelection.bottom", json!({})).unwrap();
    for i in 0..3 {
        assert!((quad_box(&mut s, clip, i)[3] - lowest).abs() < 1e-6);
    }
    // undo restores
    s.execute("edit.undo", json!({})).unwrap();
    assert!((0..3).any(|i| (quad_box(&mut s, clip, i)[3] - lowest).abs() > 1.0));
}

#[test]
fn distribute_centres_and_spaces() {
    let mut s = demo();
    let r = s.execute("graphics.newRectangle", json!({"frame": {"x": 50, "y": 480, "width": 100, "height": 40}})).unwrap();
    let clip = r["clip"].as_u64().unwrap();
    s.execute("graphics.newRectangle", json!({"clip": clip, "frame": {"x": 290, "y": 480, "width": 20, "height": 40}})).unwrap();
    s.execute("graphics.newRectangle", json!({"clip": clip, "frame": {"x": 850, "y": 480, "width": 300, "height": 40}})).unwrap();
    s.execute("graphics.selectLayer", json!({"clip": clip, "layers": [0, 1]})).unwrap();
    assert!(s.execute("graphics.distributeHorizontally", json!({})).is_err(), "needs three");
    s.execute("graphics.selectLayer", json!({"clip": clip, "layers": [0, 1, 2]})).unwrap();
    s.execute("graphics.distributeSpaceHorizontally", json!({})).unwrap();
    let b: Vec<[f64; 4]> = (0..3).map(|i| quad_box(&mut s, clip, i)).collect();
    let (g1, g2) = (b[1][0] - b[0][2], b[2][0] - b[1][2]);
    assert!((g1 - g2).abs() < 1e-6, "equal gaps {g1} {g2}");
    s.execute("graphics.distributeHorizontally", json!({})).unwrap();
    let c: Vec<f64> = (0..3).map(|i| quad_box(&mut s, clip, i)).map(|b| (b[0] + b[2]) / 2.0).collect();
    assert!(((c[1] - c[0]) - (c[2] - c[1])).abs() < 1e-6, "{c:?}");
    // vertical variants move only y
    s.execute("graphics.newRectangle", json!({"clip": clip, "frame": {"x": 780, "y": 80, "width": 40, "height": 40}})).unwrap();
    s.execute("graphics.selectLayer", json!({"clip": clip, "layers": [0, 1, 3]})).unwrap();
    let x0 = quad_box(&mut s, clip, 3)[0];
    s.execute("graphics.distributeVertically", json!({})).unwrap();
    s.execute("graphics.distributeSpaceVertically", json!({})).unwrap();
    assert!((quad_box(&mut s, clip, 3)[0] - x0).abs() < 1e-6);
}

#[test]
fn arrange_select_and_reset() {
    let mut s = demo();
    let clip = three_shapes(&mut s);
    let kind =
        |s: &mut Session, i: usize| s.execute("graphics.list", json!({"clip": clip})).unwrap()["layers"][i]["kind"].as_str().unwrap().to_string();
    s.execute("graphics.selectLayer", json!({"clip": clip, "layers": [0]})).unwrap();
    s.execute("graphics.bringToFront", json!({})).unwrap();
    assert_eq!(kind(&mut s, 2), "Rectangle");
    assert_eq!(s.state.graphic_layers, vec![2], "selection follows the layer");
    s.execute("graphics.sendBackward", json!({})).unwrap();
    assert_eq!(kind(&mut s, 1), "Rectangle");
    s.execute("graphics.sendToBack", json!({})).unwrap();
    assert_eq!(kind(&mut s, 0), "Rectangle");
    s.execute("graphics.bringForward", json!({})).unwrap();
    assert_eq!(kind(&mut s, 1), "Rectangle");
    // menu shortcuts
    let spec = |id: &str| crate::command_specs().iter().find(|c| c.id == id).unwrap();
    assert_eq!(spec("graphics.bringToFront").shortcut, Some("Cmd+Shift+]"));
    assert_eq!(spec("graphics.sendBackward").shortcut, Some("Cmd+["));
    // select next / previous layer cycles
    s.execute("graphics.selectNextLayer", json!({})).unwrap();
    assert_eq!(s.state.graphic_layers, vec![2]);
    s.execute("graphics.selectNextLayer", json!({})).unwrap();
    assert_eq!(s.state.graphic_layers, vec![0]);
    s.execute("graphics.selectPreviousLayer", json!({})).unwrap();
    assert_eq!(s.state.graphic_layers, vec![2]);
    // reset all parameters of the selected layer: position back to the centre, content kept
    s.execute("graphics.set", json!({"clip": clip, "layer": 2, "props": {"rotation": 30, "opacity": 0.5}})).unwrap();
    s.execute("graphics.resetAllParameters", json!({})).unwrap();
    let l = &layers(&s, ClipId(clip))[2];
    let (w, h) = {
        let q = s.active_sequence().unwrap();
        (q.settings.width as f64, q.settings.height as f64)
    };
    assert_eq!((l.transform.rotation, l.transform.opacity), (0.0, 1.0));
    assert_eq!((l.transform.position.x, l.transform.position.y), (w / 2.0, h / 2.0));
    let LayerContent::Shape(sh) = &l.content else { panic!() };
    assert_eq!(sh.shape, 2, "still a polygon");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(layers(&s, ClipId(clip))[2].transform.rotation, 30.0);
}

#[test]
fn select_next_graphic_and_reset_duration() {
    let mut s = demo();
    s.execute("playhead.set", json!({"time": 254016000000_i64})).unwrap();
    let a = s.execute("graphics.newText", json!({"text": "A"})).unwrap()["clip"].as_u64().unwrap();
    s.execute("playhead.set", json!({"time": 2032128000000_i64})).unwrap();
    let b = s.execute("graphics.newText", json!({"text": "B", "duration": 508032000000_i64})).unwrap()["clip"].as_u64().unwrap();
    s.execute("graphics.selectPreviousGraphic", json!({})).unwrap();
    assert_eq!(s.state.selection, vec![ClipId(a)]);
    assert!(s.playhead() < Tick::from_seconds_f64(6.0), "playhead moved onto the graphic");
    s.execute("graphics.selectNextGraphic", json!({})).unwrap();
    assert_eq!(s.state.selection, vec![ClipId(b)]);
    assert!(s.execute("graphics.selectNextGraphic", json!({})).is_err(), "no next graphic");
    // reset duration: 2 s → 5 s
    let r = s.execute("graphics.resetDuration", json!({})).unwrap();
    let rate = s.active_sequence().unwrap().settings.frame_rate;
    assert_eq!(Tick(r["duration"].as_i64().unwrap()), rate.snap_nearest(Tick::from_seconds_f64(5.0)));
    s.execute("edit.undo", json!({})).unwrap();
    let q = s.active_sequence().unwrap();
    assert_eq!(q.find_item(ClipId(b)).unwrap().1.duration, rate.snap_nearest(Tick::from_seconds_f64(2.0)));
}

#[test]
fn new_layer_from_file_places_the_image_above() {
    let mut s = demo();
    let dir = crate::media_test_util::tmp_dir("gfx-file");
    // a 4×2 24-bit BMP
    let (w, h) = (4u32, 2u32);
    let row = (w * 3).div_ceil(4) * 4;
    let size = 54 + row * h;
    let mut b = Vec::new();
    b.extend(b"BM");
    b.extend(size.to_le_bytes());
    b.extend([0u8; 4]);
    b.extend(54u32.to_le_bytes());
    b.extend(40u32.to_le_bytes());
    b.extend((w as i32).to_le_bytes());
    b.extend((h as i32).to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(24u16.to_le_bytes());
    b.extend([0u8; 24]);
    for _ in 0..h {
        for _ in 0..w {
            b.extend([0u8, 0, 255]);
        }
        b.resize(b.len() + (row - w * 3) as usize, 0);
    }
    let path = dir.join("logo.bmp");
    std::fs::write(&path, &b).unwrap();
    let t = s.playhead();
    let r = s.execute("graphics.newFromFile", json!({"path": path.to_string_lossy()})).unwrap();
    let clip = ClipId(r["clip"].as_u64().unwrap());
    let q = s.active_sequence().unwrap();
    let (tid, it) = q.find_item(clip).unwrap();
    assert_eq!(it.start, q.settings.frame_rate.snap(t));
    let ti = q.video_tracks.iter().position(|tr| tr.id == tid).unwrap();
    assert!(q.video_tracks[..ti].iter().any(|tr| tr.item_at(t).is_some()), "above the footage");
    // the anchor is the picture's centre, not the frame's, so `position` places the picture
    let anchor = it.effect("motion").unwrap().vec2_at("origin", Tick::ZERO);
    assert_eq!((anchor.x, anchor.y), (w as f64 / 2.0, h as f64 / 2.0));
    assert_eq!(s.state.selection, vec![clip]);
    assert!(s.execute("graphics.newFromFile", json!({})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Where each line of text layer `layer` starts on the canvas (the left end of its baseline),
/// with the line's text.
fn line_starts(s: &Session, clip: ClipId, layer: usize) -> Vec<(String, f64, f64)> {
    let spec = layers(s, clip).remove(layer);
    let LayerContent::Text(t) = &spec.content else { panic!("not text") };
    let l = kition_film_render::graphic_clip::text_layout(t);
    let m = kition_film_render::graphic_clip::layer_matrix(&spec);
    l.lines
        .iter()
        .map(|line| {
            let p = m.apply(kition_film_geom::Vec2::new(line.x as f64, line.baseline as f64));
            (t.text[line.range.clone()].trim_end().to_string(), p.x, p.y)
        })
        .collect()
}

fn same_places(a: &[(String, f64, f64)], b: &[(String, f64, f64)]) {
    assert_eq!(a.len(), b.len(), "{a:?} vs {b:?}");
    for (x, y) in a.iter().zip(b) {
        assert_eq!(x.0, y.0);
        assert!((x.1 - y.1).abs() < 0.05 && (x.2 - y.2).abs() < 0.05, "line `{}` moved: {x:?} -> {y:?}", x.0);
    }
}

const FOX: &str = "The quick brown fox jumps over the lazy dog";

#[test]
fn paragraph_text_wraps_in_its_box_and_hides_what_does_not_fit() {
    let mut s = demo();
    let r = s.execute("graphics.newText", json!({"text": FOX, "frame": {"x": 270, "y": 583, "width": 500, "height": 150}, "fontSize": 60})).unwrap();
    let clip = ClipId(r["clip"].as_u64().unwrap());
    let list = s.execute("graphics.list", json!({"clip": clip.0})).unwrap();
    let l = &list["layers"][0];
    assert_eq!(l["textKind"], "paragraph");
    assert_eq!(l["frame"], json!({"x": 270.0, "y": 583.0, "width": 500.0, "height": 150.0}), "the frame graphics.newText took");
    assert_eq!(l["overflow"], true, "three lines of 60 px text do not fit 150 px");
    assert_eq!(l["localArea"], json!({"x": 0.0, "y": 0.0, "width": 500.0, "height": 150.0}), "the box is the layer's bounds");
    assert_eq!(l["quad"][0], json!([270.0, 583.0]), "the position is the box's top-left corner");
    assert_eq!(l["quad"][2], json!([770.0, 733.0]));
    let shown = line_starts(&s, clip, 0);
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert!(shown.iter().all(|(_, x, _)| (*x - 270.0).abs() < 8.0), "lines start at the box's left edge: {shown:?}");

    // a taller box shows everything; the font size and scale are untouched
    s.execute("graphics.set", json!({"clip": clip.0, "props": {"boxHeight": 400}})).unwrap();
    let list = s.execute("graphics.list", json!({"clip": clip.0})).unwrap();
    assert_eq!(list["layers"][0]["overflow"], false);
    assert_eq!(list["layers"][0]["scale"], 1.0);
    assert!(line_starts(&s, clip, 0).len() >= 3);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.execute("graphics.list", json!({"clip": clip.0})).unwrap()["layers"][0]["overflow"], true);

    // point text has no box, and a vertical layer never gets one
    let r = s.execute("graphics.newText", json!({"text": "Title", "newClip": true, "track": 3})).unwrap();
    let point = s.execute("graphics.list", json!({"clip": r["clip"]})).unwrap();
    assert_eq!(point["layers"][0]["textKind"], "point");
    assert!(point["layers"][0].get("frame").is_none(), "point text has no frame: {point}");
    let r = s
        .execute(
            "graphics.newText",
            json!({"text": "Tate", "vertical": true, "frame": {"x": 960, "y": 540, "width": 300, "height": 300}, "newClip": true, "track": 4}),
        )
        .unwrap();
    assert_eq!(s.execute("graphics.list", json!({"clip": r["clip"]})).unwrap()["layers"][0]["textKind"], "point");
}

#[test]
fn text_type_converts_both_ways_and_keeps_the_text_in_place() {
    for align in ["left", "center", "right"] {
        let mut s = demo();
        let r =
            s.execute("graphics.newText", json!({"text": FOX, "frame": {"x": 270, "y": 400, "width": 500, "height": 150}, "fontSize": 60})).unwrap();
        let clip = ClipId(r["clip"].as_u64().unwrap());
        // scaled and turned, so that the anchor arithmetic matters
        s.execute("graphics.set", json!({"clip": clip.0, "props": {"align": align, "scale": 1.5, "scaleWidth": 1.5, "rotation": 20}})).unwrap();
        let hidden = line_starts(&s, clip, 0);
        assert_eq!(hidden.len(), 2, "the box hides the third line");
        s.execute("graphics.set", json!({"clip": clip.0, "props": {"boxHeight": 0}})).unwrap();
        let before = line_starts(&s, clip, 0);
        assert!(before.len() >= 3);
        s.execute("edit.undo", json!({})).unwrap();
        let position = layers(&s, clip)[0].transform.position;

        // paragraph → point: every line stays where it was, also the hidden one
        let r = s.execute("graphics.setTextType", json!({"clip": clip.0, "textKind": "point"})).unwrap();
        assert_eq!(r, json!({"clip": clip.0, "layer": 0, "textKind": "point", "changed": true}));
        let list = s.execute("graphics.list", json!({"clip": clip.0})).unwrap();
        assert_eq!(list["layers"][0]["textKind"], "point", "{align}");
        let spec = layers(&s, clip).remove(0);
        assert_eq!(text_of(&spec).lines().count(), before.len(), "the wrapped lines became real lines: {:?}", text_of(&spec));
        assert_eq!(text_of(&spec).replace('\n', " "), FOX, "nothing but the line breaks changed");
        assert_eq!(spec.transform.position, position, "the layer's position is untouched ({align})");
        assert!(
            spec.transform.anchor.y < -1.0,
            "the anchor, still on the box's old corner, is above the first baseline: {:?}",
            spec.transform.anchor
        );
        same_places(&before, &line_starts(&s, clip, 0));
        // again: nothing to do
        assert_eq!(s.execute("graphics.setTextType", json!({"clip": clip.0, "textKind": "point"})).unwrap()["changed"], false);

        // point → paragraph: a box fitted to the text, which still does not move
        s.execute("graphics.setTextType", json!({"clip": clip.0, "textKind": "paragraph"})).unwrap();
        let list = s.execute("graphics.list", json!({"clip": clip.0})).unwrap();
        let l = &list["layers"][0];
        assert_eq!(l["textKind"], "paragraph");
        assert_eq!(l["overflow"], false, "the fitted box shows every line");
        let widest = 500.0;
        assert!(l["frame"]["width"].as_f64().unwrap() <= widest + 2.0 && l["frame"]["width"].as_f64().unwrap() > 200.0, "{}", l["frame"]);
        let spec = layers(&s, clip).remove(0);
        assert_eq!(spec.transform.position, position);
        // the anchor is level with the box's top again; the fitted box is narrower than the old
        // one, so centred and right-aligned text leave the anchor to its left
        let a = spec.transform.anchor;
        assert!(a.y.abs() < 1e-3 && a.x < 1e-3 && (align != "left" || a.x.abs() < 1e-3), "{align}: {a:?}");
        same_places(&before, &line_starts(&s, clip, 0));

        // each conversion is one undo step
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(s.execute("graphics.list", json!({"clip": clip.0})).unwrap()["layers"][0]["textKind"], "point");
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(s.execute("graphics.list", json!({"clip": clip.0})).unwrap()["layers"][0]["textKind"], "paragraph");
        same_places(&hidden, &line_starts(&s, clip, 0));
        s.execute("edit.redo", json!({})).unwrap();
        same_places(&before, &line_starts(&s, clip, 0));
    }
}

#[test]
fn text_type_refuses_what_it_cannot_convert() {
    let mut s = Session::default();
    assert!(s.execute("graphics.setTextType", json!({"textKind": "point"})).is_err(), "no sequence");
    let mut s = demo();
    let r = s.execute("graphics.newText", json!({"text": "Title"})).unwrap();
    let clip = r["clip"].as_u64().unwrap();
    assert!(s.execute("graphics.setTextType", json!({"clip": clip})).is_err(), "no textKind");
    assert!(s.execute("graphics.setTextType", json!({"clip": clip, "textKind": "wavy"})).is_err());
    s.execute("graphics.newShape", json!({"shape": "ellipse", "clip": clip})).unwrap();
    let e = s.execute("graphics.setTextType", json!({"clip": clip, "layer": 1, "textKind": "paragraph"})).unwrap_err();
    assert!(e.to_string().contains("not a text layer"), "{e}");
    s.execute("graphics.newText", json!({"text": "Tate", "vertical": true, "clip": clip})).unwrap();
    let e = s.execute("graphics.setTextType", json!({"clip": clip, "layer": 2, "textKind": "paragraph"})).unwrap_err();
    assert!(e.to_string().contains("vertical"), "{e}");
    // a point-text layer keeps its own line breaks when it gets a box
    s.execute("graphics.setText", json!({"clip": clip, "layer": 0, "text": "one\ntwo words\n\nfour"})).unwrap();
    let before = line_starts(&s, ClipId(clip), 0);
    s.execute("graphics.setTextType", json!({"clip": clip, "layer": 0, "textKind": "paragraph"})).unwrap();
    same_places(&before, &line_starts(&s, ClipId(clip), 0));
    s.execute("graphics.setTextType", json!({"clip": clip, "layer": 0, "textKind": "point"})).unwrap();
    assert_eq!(text_of(&layers(&s, ClipId(clip))[0]), "one\ntwo words\n\nfour");
}

#[test]
fn a_layer_saved_before_the_box_height_existed_can_still_get_one() {
    let mut s = demo();
    let r = s.execute("graphics.newText", json!({"text": FOX, "frame": {"x": 960, "y": 540, "width": 500, "height": 150}, "fontSize": 60})).unwrap();
    let clip = ClipId(r["clip"].as_u64().unwrap());
    s.edit_sequence("old file", |q, _, _| {
        let (_, it) = q.find_item_mut(clip).unwrap();
        let ei = layer_indices(&it.effects)[0];
        it.effects[ei].params.remove("boxHeight");
        Ok(())
    })
    .unwrap();
    let list = s.execute("graphics.list", json!({"clip": clip.0})).unwrap();
    assert_eq!(list["layers"][0]["frame"]["width"], json!(500.0));
    assert!(list["layers"][0]["frame"].get("height").is_none(), "as tall as its text: the height is left out");
    assert_eq!(list["layers"][0]["overflow"], false);
    s.execute("graphics.set", json!({"clip": clip.0, "props": {"boxHeight": 100}})).unwrap();
    assert_eq!(s.execute("graphics.list", json!({"clip": clip.0})).unwrap()["layers"][0]["frame"]["height"], json!(100.0));
}

#[test]
fn select_layer_can_keep_the_clip_selection() {
    // Upstream's empty Program-monitor click clears the selected layers only (graphics.rs
    // `monitor_overlay`): the clips selected beside the graphic stay selected.
    let mut s = demo();
    let c = ClipId(s.execute("graphics.newText", json!({"text": "Keep"})).unwrap()["clip"].as_u64().unwrap());
    let other = s.active_sequence().unwrap().video_tracks.iter().flat_map(|t| t.items.iter()).map(|i| i.id).find(|id| *id != c).unwrap();
    s.execute("timeline.select", json!({"clips": [c.0, other.0]})).unwrap();
    s.execute("graphics.selectLayer", json!({"clip": c.0, "layers": [0]})).unwrap();
    assert_eq!(s.state.selection, vec![c], "selecting a layer selects its clip alone");
    s.execute("timeline.select", json!({"clips": [c.0, other.0]})).unwrap();
    let both = s.state.selection.clone();
    assert!(both.len() >= 2 && both.contains(&c), "{both:?}");
    s.state.graphic_layers = vec![0];
    s.execute("graphics.selectLayer", json!({"clip": c.0, "layers": [], "keepSelection": true})).unwrap();
    assert_eq!((s.state.selection.clone(), s.state.graphic_layers.clone()), (both, vec![]));
}

fn frame_px(img: &kition_film_render::Image, x: f64, y: f64, scale: f64) -> [f32; 4] {
    img.get(((x * scale) as usize).min(img.w - 1), ((y * scale) as usize).min(img.h - 1))
}

/// A path shape's `points` are frame pixels: a triangle given in frame coordinates
/// draws where its points are, not offset by the frame centre a second time.
#[test]
fn path_shape_points_are_frame_pixels() {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"name": "Path", "fps": 24, "width": 1920, "height": 1080, "video": 1, "audio": 1})).unwrap();
    let r = s.execute("graphics.newShape", json!({"shape": "path", "points": [[960, 300], [1200, 780], [720, 780]]})).unwrap();
    let clip = ClipId(r["clip"].as_u64().unwrap());
    s.execute("graphics.set", json!({"clip": clip.0, "props": {"fillColor": {"rgb": "#FF0000"}}})).unwrap();
    let img = s.render_program(0.25).unwrap();
    let inside = frame_px(&img, 960.0, 650.0, 0.25);
    assert!(inside[0] > 0.9 && inside[1] < 0.05 && inside[3] > 0.99, "the triangle's middle is red: {inside:?}");
    let outside = frame_px(&img, 760.0, 340.0, 0.25);
    assert!(outside[0] < 0.05, "left of the apex is empty: {outside:?}");
    // the shape's bounds are the triangle's
    let l = &layers(&s, clip)[0];
    let quad = kition_film_render::graphic_clip::layer_quad(l);
    let (x0, x1) = (quad.iter().map(|q| q.x).fold(f64::MAX, f64::min), quad.iter().map(|q| q.x).fold(f64::MIN, f64::max));
    let (y0, y1) = (quad.iter().map(|q| q.y).fold(f64::MAX, f64::min), quad.iter().map(|q| q.y).fold(f64::MIN, f64::max));
    assert!(
        (x0 - 720.0).abs() < 1.0 && (x1 - 1200.0).abs() < 1.0 && (y0 - 300.0).abs() < 1.0 && (y1 - 780.0).abs() < 1.0,
        "bounds {x0} {y0} {x1} {y1}"
    );
}

/// With the fill off, an Outer stroke draws the outline outside the shape, not the whole
/// shape in the stroke colour (as Center and Inner strokes already did).
#[test]
fn outer_stroke_without_fill_draws_only_the_outline() {
    for kind in ["outer", "center", "inner"] {
        let mut s = Session::default();
        s.execute("sequence.new", json!({"name": "Stroke", "fps": 24, "width": 1920, "height": 1080, "video": 1, "audio": 1})).unwrap();
        let r = s.execute("graphics.newShape", json!({"shape": "rectangle", "frame": {"x": 560, "y": 340, "width": 800, "height": 400}})).unwrap();
        let clip = r["clip"].as_u64().unwrap();
        s.execute(
            "graphics.set",
            json!({"clip": clip, "props": {"fill": false, "stroke": true, "strokeColor": {"rgb": "#00FF00"}, "strokeWidth": 20, "strokeType": kind}}),
        )
        .unwrap();
        let img = s.render_program(0.25).unwrap();
        let centre = frame_px(&img, 960.0, 540.0, 0.25);
        assert!(centre[1] < 0.05, "{kind}: the inside stays empty: {centre:?}");
        // the edge (x = 560) carries the stroke
        let edge = frame_px(
            &img,
            if kind == "inner" {
                566.0
            } else if kind == "outer" {
                554.0
            } else {
                560.0
            },
            540.0,
            0.25,
        );
        assert!(edge[1] > 0.5, "{kind}: the outline is drawn: {edge:?}");
    }
}
