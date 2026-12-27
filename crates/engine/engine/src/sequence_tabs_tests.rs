//! The Timeline's sequence tabs: closing the others, reordering, and what the person's view state
//! keeps of them (the open tabs in order, the active one, and each sequence's zoom, scroll and
//! track heights; never the project file).

use super::*;
use kition_film_project::SequenceView;
use kition_media_time::{TICKS_PER_SECOND, Tick};
use serde_json::json;

/// The demo project with two more sequences open: tabs [main, b, c], `c` active.
fn three_tabs() -> (Session, [ItemId; 3]) {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    let main = s.state.active_sequence.unwrap();
    let mut new = |name: &str| ItemId(s.execute("sequence.new", json!({"name": name})).unwrap()["sequence"].as_u64().unwrap());
    let (b, c) = (new("B"), new("C"));
    assert_eq!(s.state.open_sequences, [main, b, c]);
    assert_eq!(s.state.active_sequence, Some(c));
    (s, [main, b, c])
}

fn view(pixels_per_second: f64, scroll: f64) -> SequenceView {
    SequenceView {
        pixels_per_second,
        scroll: Tick::from_seconds_f64(scroll),
        video_scroll: 12.0,
        audio_scroll: 7.0,
        video_track_height: 90.0,
        audio_track_height: 40.0,
    }
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("kition-film-tabs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn close_others_keeps_one_tab_and_shows_it() {
    let (mut s, [main, b, c]) = three_tabs();
    // from the active tab
    assert_eq!(s.execute("sequence.closeOthers", json!({})).unwrap()["closed"], json!(2));
    assert_eq!((s.state.open_sequences.clone(), s.state.active_sequence), (vec![c], Some(c)));
    // from another tab: that one becomes the active one
    let (mut s, _) = three_tabs();
    s.drain_events();
    s.execute("sequence.closeOthers", json!({"id": b.0})).unwrap();
    assert_eq!((s.state.open_sequences.clone(), s.state.active_sequence), (vec![b], Some(b)));
    assert!(s.drain_events().contains(&Event::OpenSequence(b)));
    // a sequence that is not open cannot be the one to keep
    s.execute("sequence.close", json!({})).unwrap();
    assert!(s.execute("sequence.closeOthers", json!({"id": main.0})).is_err());
}

#[test]
fn a_tab_moves_to_another_place_among_the_tabs() {
    let (mut s, [main, b, c]) = three_tabs();
    let (revision, steps) = (s.revision, s.history.undo.len());
    s.execute("sequence.moveTab", json!({"id": c.0, "index": 0})).unwrap();
    assert_eq!(s.state.open_sequences, [c, main, b]);
    assert_eq!(s.state.active_sequence, Some(c), "moving a tab does not change which is shown");
    s.execute("sequence.moveTab", json!({"id": c.0, "index": 1})).unwrap();
    assert_eq!(s.state.open_sequences, [main, c, b]);
    // past the end is the end; the active tab is the default
    assert_eq!(s.execute("sequence.moveTab", json!({"index": u64::MAX})).unwrap()["index"], json!(2));
    assert_eq!(s.state.open_sequences, [main, b, c]);
    // not an undo step, not an edit
    assert_eq!((s.revision, s.history.undo.len()), (revision, steps));
    s.execute("sequence.close", json!({"id": b.0})).unwrap();
    assert!(s.execute("sequence.moveTab", json!({"id": b.0, "index": 0})).is_err());
    assert!(s.execute("sequence.moveTab", json!({"id": c.0})).is_err());
}

/// A project file keeps no view: it reopens on its first sequence. What was open (the tabs in
/// order, the active one, each sequence's zoom and scroll) is the person's view state, which
/// `restore_project_view` puts back.
#[test]
fn a_saved_project_reopens_with_its_tabs_and_their_views_from_the_view_state() {
    let (mut s, [main, b, c]) = three_tabs();
    s.execute("sequence.moveTab", json!({"id": c.0, "index": 0})).unwrap();
    s.execute("sequence.open", json!({"id": b.0})).unwrap();
    s.state.timeline_views.insert(main, view(12.5, 3.0));
    s.state.timeline_views.insert(b, view(400.0, 0.25));
    let dir = temp_dir("reopen");
    let path = dir.join("tabs.kfilm").to_string_lossy().to_string();
    s.execute("file.saveAs", json!({"path": path})).unwrap();
    let kept = s.project_view();

    let mut t = Session::default();
    t.execute("file.open", json!({"path": path})).unwrap();
    assert_eq!((t.state.open_sequences.clone(), t.state.active_sequence), (vec![main], Some(main)), "the file keeps no view");
    assert!(t.state.timeline_views.is_empty());
    t.restore_project_view(kept.clone());
    assert_eq!(t.state.open_sequences, [c, main, b]);
    assert_eq!(t.state.active_sequence, Some(b));
    assert_eq!(t.state.timeline_views.get(&main), Some(&view(12.5, 3.0)));
    assert_eq!(t.state.timeline_views.get(&b), Some(&view(400.0, 0.25)));
    assert_eq!(t.state.timeline_views.get(&c), None, "a sequence that was never shown has no view");
    assert!(!t.is_dirty());

    // a view with every tab closed (or of a session that never showed a sequence): the project
    // stays on its first sequence, not on an empty Timeline, and still knows the views
    s.execute("sequence.closeOthers", json!({})).unwrap();
    s.execute("sequence.close", json!({})).unwrap();
    let mut w = Session::default();
    w.execute("file.open", json!({"path": path})).unwrap();
    w.restore_project_view(s.project_view());
    assert_eq!((w.state.open_sequences.clone(), w.state.active_sequence), (vec![main], Some(main)));
    assert_eq!(w.state.timeline_views.get(&b), Some(&view(400.0, 0.25)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A view state is not trusted: ids of things that are not sequences, repeats and numbers out of
/// range are dropped or brought into range.
#[test]
fn a_damaged_view_state_is_cleaned_up() {
    let (s, [main, b, c]) = three_tabs();
    let footage = s.project.sequence(main).unwrap().video_tracks[0].items[0].item;
    let view: kition_film_project::ProjectView = serde_json::from_value(json!({
        "openSequences": [c.0, 999_999, footage.0, c.0, b.0],
        "activeSequence": 999_999,
        "sequences": {
            b.0.to_string(): {"pixelsPerSecond": 1e300, "scroll": -5 * TICKS_PER_SECOND, "videoScroll": 1e30, "audioScroll": -1.0, "videoTrackHeight": 0.0, "audioTrackHeight": 1e9},
            "999999": {"pixelsPerSecond": 40.0, "scroll": 0, "videoTrackHeight": 60.0, "audioTrackHeight": 56.0},
            footage.0.to_string(): {"pixelsPerSecond": 40.0, "scroll": 0, "videoTrackHeight": 60.0, "audioTrackHeight": 56.0},
        },
    }))
    .unwrap();
    let mut t = s;
    t.restore_project_view(view);
    assert_eq!(t.state.open_sequences, [c, b]);
    assert_eq!(t.state.active_sequence, Some(c), "an active tab that is not open: the first tab");
    assert_eq!(t.state.timeline_views.len(), 1);
    let v = t.state.timeline_views[&b];
    assert!(v.pixels_per_second <= 1e5 && v.scroll == Tick::ZERO && v.video_scroll <= 1e6 && v.audio_scroll == 0.0);
    assert!(v.video_track_height >= 8.0 && v.audio_track_height <= 600.0);
}

#[test]
fn the_view_of_a_deleted_sequence_is_forgotten() {
    let (mut s, [main, b, c]) = three_tabs();
    for id in [main, b, c] {
        s.state.timeline_views.insert(id, view(40.0, 0.0));
    }
    s.execute("project.delete", json!({"items": [b.0]})).unwrap();
    assert_eq!(s.state.timeline_views.keys().copied().collect::<Vec<_>>(), [main, c]);
    assert_eq!(s.state.open_sequences, [main, c]);
    // the view state never names it either
    assert_eq!(s.project_view().open_sequences, [main, c]);
}

#[test]
fn n31_history_restores_a_sequence_to_an_empty_timeline_without_reopening_closed_tabs() {
    let mut s = Session::default();
    s.execute("file.newProject", json!({"name": "History tabs"})).unwrap();
    let id = ItemId(s.execute("sequence.new", json!({"name": "First"})).unwrap()["sequence"].as_u64().unwrap());
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.state.active_sequence.is_none());
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(s.state.active_sequence, Some(id));
    assert_eq!(s.state.open_sequences, [id]);
    s.execute("project.delete", json!({"items": [id.0]})).unwrap();
    assert!(s.state.active_sequence.is_none());
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.state.active_sequence, Some(id));
    assert_eq!(s.state.open_sequences, [id]);
    s.execute("sequence.close", json!({"id": id.0})).unwrap();
    s.execute("clip.rename", json!({"id": id.0, "name": "Renamed"})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("edit.redo", json!({})).unwrap();
    assert!(s.state.active_sequence.is_none(), "an ordinary history edit must respect a deliberately closed tab");
    assert!(s.state.open_sequences.is_empty());
}

#[test]
fn tab_fallback_after_undo_follows_tab_order() {
    let (mut s, [main, b, c]) = three_tabs();
    s.execute("sequence.moveTab", json!({"id": b.0, "index": 2})).unwrap();
    let d = ItemId(s.execute("sequence.new", json!({"name": "D"})).unwrap()["sequence"].as_u64().unwrap());
    assert_eq!(s.state.open_sequences, [main, c, b, d]);
    assert_eq!(s.state.active_sequence, Some(d));

    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.state.open_sequences, [main, c, b]);
    assert_eq!(s.state.active_sequence, Some(b), "undo bypassed the last open tab");
    // Redo brings back the project item without displacing the tab the user chose.
    s.execute("sequence.open", json!({"id": c.0})).unwrap();
    s.execute("edit.redo", json!({})).unwrap();
    assert!(s.project.sequence(d).is_some());
    assert_eq!(s.state.open_sequences, [main, c, b]);
    assert_eq!(s.state.active_sequence, Some(c));
}

#[test]
fn tab_fallback_after_deleting_the_only_open_tab() {
    let (mut s, [main, b, c]) = three_tabs();
    s.execute("sequence.closeOthers", json!({})).unwrap();
    s.execute("project.delete", json!({"items": [c.0]})).unwrap();
    assert!(s.project.sequence(main).is_some() && s.project.sequence(b).is_some());
    assert!(s.state.open_sequences.is_empty());
    assert!(s.state.active_sequence.is_none(), "deletion activated a deliberately closed sequence");

    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.state.open_sequences, [c]);
    assert_eq!(s.state.active_sequence, Some(c));
    s.execute("edit.redo", json!({})).unwrap();
    assert!(s.state.open_sequences.is_empty());
    assert!(s.state.active_sequence.is_none());
}

#[test]
fn tab_fallback_after_batch_delete_skips_all_removed_tabs() {
    let (mut s, [main, b, c]) = three_tabs();
    s.execute("sequence.close", json!({"id": main.0})).unwrap();
    let d = ItemId(s.execute("sequence.new", json!({"name": "D"})).unwrap()["sequence"].as_u64().unwrap());
    s.execute("project.delete", json!({"items": [c.0, d.0]})).unwrap();
    assert_eq!(s.state.open_sequences, [b]);
    assert_eq!(s.state.active_sequence, Some(b), "batch deletion activated a closed tab");
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.project.sequence(c).is_some() && s.project.sequence(d).is_some());
    assert_eq!(s.state.open_sequences, [b]);
    assert_eq!(s.state.active_sequence, Some(b));
}

#[test]
fn tab_context_close_cannot_erase_the_cross_sequence_clipboard() {
    let (mut s, [main, b, c]) = three_tabs();
    s.execute("sequence.open", json!({"id":main.0})).unwrap();
    let clip = s.active_sequence().unwrap().video_tracks[0].items[0].id;
    s.execute("timeline.select", json!({"clips":[clip.0], "linked":false})).unwrap();
    s.execute("sequence.close", json!({"id":c.0})).unwrap();
    assert_eq!(s.state.selection, [clip], "closing an inactive tab keeps the selection");
    s.execute("edit.copy", json!({})).unwrap();
    let copied = s.state.clipboard.len();
    assert!(copied > 0);
    s.execute("sequence.close", json!({"id":main.0})).unwrap();
    assert_eq!(s.state.active_sequence, Some(b));
    let copy = s.execute("edit.copy", json!({}));
    assert_eq!(s.state.clipboard.len(), copied, "a stale selection erased the clipboard");
    assert!(copy.is_err());
    assert!(s.state.selection.is_empty());
}

#[test]
fn tab_context_simplify_targets_the_caption_at_the_new_playhead() {
    let (mut s, [_, _, source]) = three_tabs();
    s.execute("caption.add", json!({"time":0,"text":"Source"})).unwrap();
    let old = s.state.caption_selection[0];
    s.execute("sequence.simplify", json!({})).unwrap();
    let fresh = s.active_sequence().unwrap().caption_tracks[0].captions[0].id;
    assert_ne!(fresh, old);
    s.execute("caption.setText", json!({"text":"Copy"})).expect("the source caption hid the copy under the playhead");
    assert_eq!(s.active_sequence().unwrap().find_caption(fresh).unwrap().1.text, "Copy");
    assert_eq!(s.project.sequence(source).unwrap().find_caption(old).unwrap().1.text, "Source");
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.state.active_sequence, Some(source));
    assert_eq!(s.active_sequence().unwrap().find_caption(old).unwrap().1.text, "Source");
}

#[test]
fn tab_context_deleted_sequence_releases_its_trim_monitor() {
    let (mut s, [main, b, c]) = three_tabs();
    s.execute("sequence.open", json!({"id":main.0})).unwrap();
    let clip = s.active_sequence().unwrap().video_tracks[0].items[0].id;
    s.execute("trim.selectEditPoint", json!({"clip":clip.0,"edge":"out"})).unwrap();
    assert_eq!(s.execute("trim.monitor", json!({})).unwrap()["active"], true);
    s.execute("project.delete", json!({"items":[main.0,c.0]})).unwrap();
    assert_eq!(s.state.active_sequence, Some(b));
    assert_eq!(s.execute("trim.monitor", json!({})).unwrap()["active"], false, "deleted trim point stayed active");
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.project.sequence(main).is_some() && s.project.sequence(c).is_some());
    assert_eq!(s.state.active_sequence, Some(b));
    assert!(s.state.edit_points.is_empty());
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(s.state.active_sequence, Some(b));
    assert!(s.state.edit_points.is_empty());
}

#[test]
fn tab_context_open_and_close_others_do_not_carry_caption_selection() {
    for switch in ["sequence.open", "sequence.closeOthers", "sequence.close", "sequence.new"] {
        let (mut s, [_, b, c]) = three_tabs();
        s.execute("caption.add", json!({"time":0,"text":"Source"})).unwrap();
        assert_eq!(s.state.caption_selection.len(), 1);
        let params = match switch {
            "sequence.new" => json!({"name":"Another"}),
            "sequence.close" => json!({"id":c.0}),
            _ => json!({"id":b.0}),
        };
        s.execute(switch, params).unwrap();
        assert_ne!(s.state.active_sequence, Some(c));
        assert!(s.state.caption_selection.is_empty(), "{switch} retained a caption from another sequence");
        assert!(!s.is_enabled("edit.delete"));
    }
}

#[test]
fn tab_context_mask_is_private_to_its_timeline() {
    let (mut s, [main, b, _]) = three_tabs();
    s.execute("sequence.open", json!({"id":main.0})).unwrap();
    let clip = s.active_sequence().unwrap().video_tracks[0].items[0].id;
    s.execute("timeline.select", json!({"clips":[clip.0], "linked":false})).unwrap();
    s.execute("effect.apply", json!({"effect":"invert"})).unwrap();
    s.execute("mask.add", json!({"effect":"invert","shape":"ellipse","center":[480,540],"size":[600,600]})).unwrap();
    assert!(s.state.selected_mask.is_some());
    let saved = s.call_state();
    s.set_call_context(Some(b.0), None, &[]).unwrap();
    assert!(s.state.selected_mask.is_none(), "a temporary call saw the old mask");
    s.restore_call_state(&saved);
    assert_eq!(s.call_state(), saved, "a temporary call must restore the editor selection");
    s.execute("sequence.open", json!({"id":b.0})).unwrap();
    assert!(s.state.selected_mask.is_none(), "the new tab retained the source mask");
    s.execute("project.delete", json!({"items":[main.0]})).unwrap();
    s.restore_call_state(&saved);
    assert!(s.state.selected_mask.is_none(), "restoring a removed tab revived its mask");
}

#[test]
fn tab_context_new_sequence_keeps_its_placed_clips_without_inheriting_graphic_layers() {
    let (mut s, [_, _, source]) = three_tabs();
    s.execute("graphics.newText", json!({"text":"Card"})).unwrap();
    assert_eq!(s.state.graphic_layers, [0]);
    let media = s.project.items.values().find(|it| it.name == "Desert_Dunes.mp4").unwrap().id;
    s.execute("sequence.new", json!({"name":"From media","fromItem":media.0})).unwrap();
    let q = s.active_sequence().unwrap();
    assert!(!s.state.selection.is_empty());
    assert!(s.state.selection.iter().all(|id| q.find_item(*id).is_some()));
    assert!(s.state.graphic_layers.is_empty(), "a graphic layer followed the tab change");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.state.active_sequence, Some(source));
    assert!(s.state.selection.is_empty());
}

#[test]
fn tab_context_temporary_switch_preserves_the_trim_monitor_counters() {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    for track in ["V2", "V3", "A2", "A3"] {
        s.execute("timeline.setTrack", json!({"track":track,"syncLock":false})).unwrap();
    }
    let clip = s.active_sequence().unwrap().video_tracks[0].items[1].id;
    s.execute("trim.selectEditPoint", json!({"clip":clip.0,"edge":"in","kind":"ripple"})).unwrap();
    s.execute("trim.forward", json!({})).unwrap();
    let info = s.execute("trim.monitor", json!({})).unwrap();
    assert_eq!(info["inShift"], 1);
    let saved = s.call_state();
    s.execute("sequence.new", json!({"name":"Temporary"})).unwrap();
    s.restore_call_state(&saved);
    assert_eq!(s.execute("trim.monitor", json!({})).unwrap(), info, "switching away lost the trim shift");

    // A temporary command can also clear the point before changing focus.
    s.execute("trim.clear", json!({})).unwrap();
    s.restore_call_state(&saved);
    assert_eq!(s.execute("trim.monitor", json!({})).unwrap(), info, "restoring the cut lost the trim shift");

    // Opaque snapshots from before the counters were included still restore the cut.
    let mut older = serde_json::to_value(&saved).unwrap();
    older.as_object_mut().unwrap().remove("trimShift");
    s.restore_call_state(&serde_json::from_value(older).unwrap());
    let restored = s.execute("trim.monitor", json!({})).unwrap();
    assert_eq!(restored["incoming"]["clip"], clip.0);
    assert_eq!(restored["inShift"], 0);
}
