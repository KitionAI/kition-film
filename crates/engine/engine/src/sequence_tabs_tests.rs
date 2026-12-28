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

fn two_titles() -> (Session, u64, u64) {
    let (mut s, _) = three_tabs();
    let mut title = |time| {
        let id = s.execute("graphics.newText", json!({"text":"Back","newClip":true,"time":time})).unwrap()["clip"].as_u64().unwrap();
        s.execute("graphics.newText", json!({"clip":id,"text":"Front"})).unwrap();
        id
    };
    let (a, b) = (title(0), title(10 * TICKS_PER_SECOND));
    (s, a, b)
}

#[test]
fn tab_context_reopening_the_active_sequence_edits_the_right_title_layer() {
    // Open in Timeline from the Project panel clears the clip selection even on the current tab.
    for (time, selected, expected) in [(0, vec![0], ["Edited", "Front"]), (10, vec![], ["Back", "Edited"]), (10, vec![0], ["Back", "Edited"])] {
        let (mut s, a, b) = two_titles();
        let id = s.state.active_sequence.unwrap();
        s.execute("playhead.set", json!({"time":time * TICKS_PER_SECOND})).unwrap();
        s.execute("graphics.selectLayer", json!({"clip":a,"layers":selected})).unwrap();
        s.execute("sequence.open", json!({"id":id.0})).unwrap();
        assert!(s.state.selection.is_empty());
        s.execute("graphics.setText", json!({"text":"Edited"})).unwrap();
        let edited = if time == 0 { a } else { b };
        for clip in [a, b] {
            let layers = s.execute("graphics.list", json!({"clip":clip})).unwrap();
            let text = if clip == edited { expected } else { ["Back", "Front"] };
            assert_eq!(layers["layers"][0]["text"], text[0], "clip {clip}, playhead {time}, selected {selected:?}");
            assert_eq!(layers["layers"][1]["text"], text[1]);
        }
    }
}

#[test]
fn tab_context_changing_the_primary_title_drops_the_previous_layer() {
    let (mut s, a, b) = two_titles();
    s.execute("graphics.selectLayer", json!({"clip":a,"layers":[0]})).unwrap();
    s.execute("timeline.select", json!({"clips":[b],"add":true})).unwrap();
    assert_eq!(s.state.graphic_layers, [0]);
    s.execute("timeline.select", json!({"clips":[a],"toggle":true})).unwrap();
    assert_eq!(s.state.selection, [ClipId(b)]);
    assert!(s.state.graphic_layers.is_empty(), "the remaining title inherited a layer");
}

#[test]
fn tab_context_an_explicit_layer_selection_can_switch_titles() {
    let (mut s, a, b) = two_titles();
    for clip in [a, b] {
        s.execute("graphics.selectLayer", json!({"clip":clip,"layers":[0]})).unwrap();
        assert_eq!(s.graphic_layer_owner(), Some(ClipId(clip)));
        assert_eq!(s.state.graphic_layers, [0]);
    }
    s.execute("edit.deselectAll", json!({})).unwrap();
    assert_eq!(crate::graphics::target_clip(&s, &Value::Null), Some(ClipId(a)));
    assert!(s.state.graphic_layers.is_empty(), "deselecting clips gave the playhead title a layer");
}

#[test]
fn tab_context_following_the_playhead_between_titles_drops_the_previous_layer() {
    let (mut s, a, b) = two_titles();
    s.execute("sequence.selectionFollowsPlayhead", json!({"on":true})).unwrap();
    s.execute("graphics.selectLayer", json!({"clip":a,"layers":[0]})).unwrap();
    s.execute("playhead.set", json!({"time":TICKS_PER_SECOND})).unwrap();
    assert_eq!(s.state.graphic_layers, [0]);
    s.execute("playhead.set", json!({"time":10 * TICKS_PER_SECOND})).unwrap();
    assert_eq!(s.state.selection, [ClipId(b)]);
    assert!(s.state.graphic_layers.is_empty(), "the next title inherited a layer");
}

#[test]
fn tab_context_an_explicit_title_uses_its_own_default_layer() {
    let (mut s, a, b) = two_titles();
    s.execute("graphics.selectLayer", json!({"clip":a,"layers":[0]})).unwrap();
    s.execute("graphics.setText", json!({"clip":b,"text":"Default"})).unwrap();
    let title = s.execute("graphics.list", json!({"clip":b})).unwrap();
    assert_eq!(title["layers"][0]["text"], "Back");
    assert_eq!(title["layers"][1]["text"], "Default");
    s.execute("graphics.setText", json!({"clip":b,"layer":0,"text":"Explicit"})).unwrap();
    s.execute("graphics.setText", json!({"text":"Selected"})).unwrap();
    assert_eq!(s.execute("graphics.list", json!({"clip":b})).unwrap()["layers"][0]["text"], "Explicit");
    assert_eq!(s.execute("graphics.list", json!({"clip":a})).unwrap()["layers"][0]["text"], "Selected");
}

#[test]
fn tab_context_deleting_a_layer_on_another_title_keeps_the_selection() {
    let (mut s, a, b) = two_titles();
    s.execute("graphics.selectLayer", json!({"clip":a,"layers":[0]})).unwrap();
    s.execute("graphics.deleteLayer", json!({"clip":b})).unwrap();
    let title = s.execute("graphics.list", json!({"clip":b})).unwrap();
    assert_eq!(title["layers"][0]["text"], "Back");
    assert_eq!(s.graphic_layer_owner(), Some(ClipId(a)));
    assert_eq!(s.state.graphic_layers, [0]);
    s.execute("graphics.deleteLayer", json!({"clip":a})).unwrap();
    assert!(s.state.graphic_layers.is_empty());
}

fn linked_titles(pinned: bool) -> (Session, u64, u64) {
    let (mut s, first, _) = two_titles();
    s.execute("graphics.newText", json!({"clip":first,"text":"Top"})).unwrap();
    if pinned {
        s.execute("graphics.pin", json!({"clip":first,"layer":0,"to":"frame"})).unwrap();
    }
    let item = s.execute("graphics.upgradeToSourceGraphic", json!({"clip":first})).unwrap()["item"].clone();
    let copy = s.execute("timeline.place", json!({"item":item,"track":"V1","time":20 * TICKS_PER_SECOND})).unwrap();
    (s, first, copy["clips"][0].as_u64().unwrap())
}

#[test]
fn tab_context_deleting_a_sibling_on_a_linked_copy_keeps_the_selected_layer() {
    let (mut s, first, copy) = linked_titles(true);
    s.execute("graphics.selectLayer", json!({"clip":first,"layers":[1]})).unwrap();
    let selected = s.execute("graphics.list", json!({"clip":first})).unwrap()["layers"][1]["uid"].clone();
    assert_ne!(selected, 0);
    s.execute("graphics.deleteLayer", json!({"clip":copy,"layer":0})).unwrap();
    s.execute("graphics.setText", json!({"text":"Edited"})).unwrap();
    assert_eq!(s.graphic_layer_owner(), Some(ClipId(first)));
    for clip in [first, copy] {
        let title = s.execute("graphics.list", json!({"clip":clip})).unwrap();
        assert_eq!(title["layers"][0]["uid"], selected);
        assert_eq!(title["layers"][0]["text"], "Edited");
        assert_eq!(title["layers"][1]["text"], "Top");
    }
}

#[test]
fn tab_context_a_linked_deletion_drops_only_removed_layers_even_without_uids() {
    for pinned in [false, true] {
        let (mut s, first, copy) = linked_titles(pinned);
        s.execute("graphics.selectLayer", json!({"clip":copy,"layers":[2,1,0]})).unwrap();
        s.execute("graphics.deleteLayer", json!({"clip":first,"layer":"Front"})).unwrap();
        assert_eq!(s.state.graphic_layers, [1, 0]);
        s.execute("graphics.deleteLayer", json!({"clip":first})).unwrap();
        assert_eq!(s.state.graphic_layers, [0]);
    }
}

#[test]
fn tab_context_deleting_the_selected_layer_on_a_linked_copy_clears_its_selection() {
    let (mut s, first, copy) = linked_titles(true);
    s.execute("timeline.select", json!({"clips":[]})).unwrap();
    s.execute("playhead.set", json!({"time":0})).unwrap();
    s.execute("graphics.selectLayer", json!({"clip":first,"layers":[1],"keepSelection":true})).unwrap();
    s.execute("graphics.deleteLayer", json!({"clip":copy,"layer":1})).unwrap();
    assert!(s.state.graphic_layers.is_empty());
    assert!(s.state.selection.is_empty());
}

#[test]
fn tab_context_a_linked_deletion_resolves_divergent_copies_by_layer_uid() {
    let (mut s, first, copy) = linked_titles(true);
    // Another project writer moved Top to the back of the selected instance
    // and removed Front's ID on the other instance.
    s.edit_sequence("Independent layer edit", |seq, _, _| {
        for clip in [first, copy] {
            let effects = &mut seq.find_item_mut(ClipId(clip)).unwrap().1.effects;
            let layers = kition_film_project::graphic::layer_indices(effects);
            if clip == first {
                effects.swap(layers[0], layers[2]);
            } else {
                effects[layers[1]].layer.as_mut().unwrap().uid = 0;
            }
        }
        Ok(())
    })
    .unwrap();
    s.execute("graphics.selectLayer", json!({"clip":first,"layers":[0,1]})).unwrap();
    s.execute("graphics.deleteLayer", json!({"clip":copy,"layer":0})).unwrap();
    assert_eq!(s.state.graphic_layers, [1], "only Top's ID survives");
    assert_eq!(s.execute("graphics.list", json!({"clip":first})).unwrap()["layers"][1]["text"], "Top");
}

#[test]
fn tab_context_temporary_layer_edits_follow_a_surviving_unpinned_layer() {
    for command in ["graphics.deleteLayer", "graphics.bringToFront"] {
        let (mut s, first, _) = two_titles();
        s.execute("graphics.newText", json!({"clip":first,"text":"Top"})).unwrap();
        s.execute("graphics.selectLayer", json!({"clip":first,"layers":[1]})).unwrap();
        let saved = s.call_state();
        s.execute(command, json!({"clip":first,"layer":0})).unwrap();
        s.restore_call_state(&saved);
        s.execute("graphics.setText", json!({"text":"Edited"})).unwrap();
        let title = s.execute("graphics.list", json!({"clip":first})).unwrap();
        assert_eq!(title["layers"][0]["text"], "Edited", "{command}");
        assert_eq!(title["layers"][1]["text"], "Top");
    }
}

#[test]
fn tab_context_a_temporary_reorder_of_a_linked_title_keeps_the_selected_layers_in_order() {
    for pinned in [true, false] {
        let (mut s, first, copy) = linked_titles(pinned);
        s.execute("graphics.selectLayer", json!({"clip":first,"layers":[1,0]})).unwrap();
        let saved = s.call_state();
        s.execute("graphics.bringToFront", json!({"clip":copy,"layer":0})).unwrap();
        s.restore_call_state(&saved);
        assert_eq!(s.graphic_layer_owner(), Some(ClipId(first)));
        assert_eq!(s.state.graphic_layers, [0, 2], "pinned {pinned}");
    }
}

#[test]
fn tab_context_undo_and_redo_follow_the_current_layer_on_a_linked_title() {
    let (mut s, first, copy) = linked_titles(false);
    s.execute("graphics.deleteLayer", json!({"clip":copy,"layer":0})).unwrap();
    // The person selected Front after the edit. History should follow that selection.
    s.execute("graphics.selectLayer", json!({"clip":first,"layers":[0]})).unwrap();
    for (undo, position) in [(true, 1), (false, 0)] {
        let saved = s.call_state();
        assert!(s.step_in(None, undo).unwrap().is_some());
        s.restore_layer_and_mask_selection(&saved);
        assert_eq!(s.state.graphic_layers, [position]);
        assert_eq!(s.execute("graphics.list", json!({"clip":copy})).unwrap()["layers"][position]["text"], "Front");
    }
}

#[test]
fn tab_context_a_deleted_or_ambiguous_layer_does_not_select_its_replacement() {
    for duplicate in [false, true] {
        let (mut s, first, copy) = linked_titles(false);
        if duplicate {
            s.execute("graphics.setText", json!({"clip":first,"layer":0,"text":"Front"})).unwrap();
        }
        s.execute("graphics.selectLayer", json!({"clip":first,"layers":[1]})).unwrap();
        let saved = s.call_state();
        s.execute("graphics.deleteLayer", json!({"clip":copy,"layer":1})).unwrap();
        s.restore_call_state(&saved);
        assert!(s.state.graphic_layers.is_empty(), "Top must not inherit a selection, duplicate {duplicate}");
        assert_eq!(s.execute("graphics.list", json!({"clip":first})).unwrap()["layers"][1]["text"], "Top");
    }
}

#[test]
fn tab_context_editing_layer_text_to_match_a_neighbour_keeps_the_original_slot() {
    let (mut s, a, _) = two_titles();
    s.execute("graphics.selectLayer", json!({"clip":a,"layers":[1]})).unwrap();
    let saved = s.call_state();
    s.execute("graphics.setText", json!({"clip":a,"layer":1,"text":"Back"})).unwrap();
    s.restore_call_state(&saved);
    assert_eq!(s.state.graphic_layers, [1]);
    let mut old = serde_json::to_value(saved).unwrap();
    old.as_object_mut().unwrap().remove("graphicLayerUids");
    old.as_object_mut().unwrap().remove("graphicLayerFingerprints");
    s.execute("graphics.selectLayer", json!({"clip":a,"layers":[0]})).unwrap();
    s.restore_call_state(&serde_json::from_value(old).unwrap());
    assert_eq!(s.state.graphic_layers, [1]);
}

#[test]
fn tab_context_restoring_a_mixed_selection_uses_known_ids_even_after_an_edit() {
    let (mut s, first, _) = two_titles();
    s.execute("graphics.pin", json!({"clip":first,"layer":0,"to":"frame"})).unwrap();
    s.execute("graphics.newText", json!({"clip":first,"text":"Top"})).unwrap();
    s.execute("graphics.selectLayer", json!({"clip":first,"layers":[2,1]})).unwrap();
    let saved = serde_json::to_value(s.call_state()).unwrap();
    assert_eq!(saved["graphicLayerUids"][0], 0);
    assert_ne!(saved["graphicLayerUids"][1], 0);
    s.execute("graphics.bringToFront", json!({"clip":first,"layer":0})).unwrap();
    s.execute("graphics.setText", json!({"clip":first,"layer":0,"text":"Renamed"})).unwrap();
    s.restore_call_state(&serde_json::from_value(saved).unwrap());
    assert_eq!(s.state.graphic_layers, [1, 0]);
}

#[test]
fn tab_context_assigning_ids_and_moving_a_sibling_keeps_the_same_title_layer() {
    for linked in [false, true] {
        let (mut s, first, copy) = if linked {
            linked_titles(false)
        } else {
            let (mut s, first, _) = two_titles();
            s.execute("graphics.newText", json!({"clip":first,"text":"Top"})).unwrap();
            (s, first, first)
        };
        s.execute("graphics.selectLayer", json!({"clip":first,"layers":[1]})).unwrap();
        let saved = serde_json::to_value(s.call_state()).unwrap();
        assert_eq!(saved["graphicLayerUids"], json!([0]));
        s.execute("graphics.pin", json!({"clip":copy,"layer":0,"to":"frame"})).unwrap();
        s.execute("graphics.bringToFront", json!({"clip":copy,"layer":0})).unwrap();
        s.restore_call_state(&serde_json::from_value(saved).unwrap());
        s.execute("graphics.setText", json!({"text":"Edited"})).unwrap();
        let layers = s.execute("graphics.list", json!({"clip":copy})).unwrap();
        assert_eq!(layers["layers"][0]["text"], "Edited", "linked {linked}");
        assert_eq!(layers["layers"][1]["text"], "Top");
    }
}

#[test]
fn tab_context_new_layer_ids_keep_a_mixed_selection_in_its_original_order() {
    for (selected, expected) in [([2, 1], [1, 2]), ([1, 2], [2, 1])] {
        let (mut s, first, _) = two_titles();
        s.execute("graphics.pin", json!({"clip":first,"layer":0,"to":"frame"})).unwrap();
        s.execute("graphics.newText", json!({"clip":first,"text":"Top"})).unwrap();
        s.execute("graphics.selectLayer", json!({"clip":first,"layers":selected})).unwrap();
        let saved = s.call_state();
        s.execute("graphics.bringToFront", json!({"clip":first,"layer":1})).unwrap();
        s.execute("graphics.pin", json!({"clip":first,"layer":2,"to":"frame"})).unwrap();
        s.restore_call_state(&saved);
        assert_eq!(s.state.graphic_layers, expected);
        s.execute("graphics.setText", json!({"text":"Edited"})).unwrap();
        let layers = s.execute("graphics.list", json!({"clip":first})).unwrap();
        assert_eq!(layers["layers"][expected[0]]["text"], "Edited");
    }
}

#[test]
fn tab_context_a_restored_slot_cannot_claim_another_selected_layers_id() {
    let (mut s, first, _) = two_titles();
    s.execute("graphics.pin", json!({"clip":first,"layer":0,"to":"frame"})).unwrap();
    s.execute("graphics.newText", json!({"clip":first,"text":"Top"})).unwrap();
    s.execute("graphics.selectLayer", json!({"clip":first,"layers":[2,0,1]})).unwrap();
    let mut saved = serde_json::to_value(s.call_state()).unwrap();
    // Both moved layers change their text. Only Front and Back still have known IDs.
    s.execute("graphics.bringToFront", json!({"clip":first,"layer":1})).unwrap();
    for layer in [1, 2] {
        s.execute("graphics.setText", json!({"clip":first,"layer":layer,"text":format!("Edited {layer}")})).unwrap();
    }
    s.restore_call_state(&serde_json::from_value(saved.clone()).unwrap());
    assert_eq!(s.state.graphic_layers, [0, 2]);
    // A snapshot without content information may still have the known IDs.
    saved.as_object_mut().unwrap().remove("graphicLayerFingerprints");
    s.restore_call_state(&serde_json::from_value(saved).unwrap());
    assert_eq!(s.state.graphic_layers, [0, 2]);
}

#[test]
fn tab_context_new_ids_do_not_distinguish_two_identical_unpinned_layers() {
    let (mut s, first, copy) = linked_titles(false);
    s.execute("graphics.setText", json!({"clip":first,"layer":2,"text":"Front"})).unwrap();
    s.execute("graphics.selectLayer", json!({"clip":first,"layers":[1]})).unwrap();
    let saved = s.call_state();
    s.execute("graphics.pin", json!({"clip":copy,"layer":0,"to":"frame"})).unwrap();
    s.execute("graphics.deleteLayer", json!({"clip":copy,"layer":1})).unwrap();
    s.restore_call_state(&saved);
    assert!(s.state.graphic_layers.is_empty());
}

#[test]
fn tab_context_arranging_another_title_selects_its_own_layer() {
    let (mut s, a, b) = two_titles();
    s.execute("graphics.selectLayer", json!({"clip":a,"layers":[0]})).unwrap();
    s.execute("graphics.bringToFront", json!({"clip":b})).unwrap();
    assert_eq!(s.execute("graphics.list", json!({"clip":b})).unwrap()["layers"][0]["text"], "Back");
    assert_eq!(s.graphic_layer_owner(), Some(ClipId(b)));
    assert_eq!(s.state.graphic_layers, [1]);
}

#[test]
fn tab_context_alignment_and_reset_use_the_target_title_only() {
    let (mut s, a, b) = two_titles();
    s.execute("graphics.selectLayer", json!({"clip":a,"layers":[0]})).unwrap();
    assert_eq!(s.execute("graphics.alignFrame.left", json!({"clip":b})).unwrap()["layers"], json!([1]));
    assert_eq!(s.execute("graphics.alignFrame.left", json!({"clip":b,"layers":[0]})).unwrap()["layers"], json!([0]));
    assert_eq!(s.execute("graphics.resetAllParameters", json!({"clip":b})).unwrap()["reset"], 2);
    assert_eq!(s.execute("graphics.resetAllParameters", json!({"clip":b,"layers":[1]})).unwrap()["reset"], 1);
    assert_eq!(s.execute("graphics.resetAllParameters", json!({"clip":a})).unwrap()["reset"], 1);
}

#[test]
fn tab_context_pinning_another_title_uses_its_front_layer() {
    let (mut s, a, b) = two_titles();
    s.execute("graphics.selectLayer", json!({"clip":a,"layers":[0]})).unwrap();
    assert_eq!(s.execute("graphics.pin", json!({"clip":b,"to":"frame","edges":["left"]})).unwrap()["layer"], 1);
    assert_eq!(s.execute("graphics.pin", json!({"clip":a,"to":"frame","edges":["left"]})).unwrap()["layer"], 0);
}

#[test]
fn tab_context_keeping_selected_clips_cannot_assign_layers_from_another_title() {
    let (mut s, a, b) = two_titles();
    s.execute("graphics.selectLayer", json!({"clip":a,"layers":[0]})).unwrap();
    assert!(s.execute("graphics.selectLayer", json!({"clip":b,"layers":[1],"keepSelection":true})).is_err());
    assert_eq!(s.graphic_layer_owner(), Some(ClipId(a)));
    assert_eq!(s.state.graphic_layers, [0]);
    s.execute("graphics.selectLayer", json!({"clip":a,"layers":[1],"keepSelection":true})).unwrap();
    assert_eq!(s.state.graphic_layers, [1]);
}

#[test]
fn tab_context_temporary_selection_keeps_layers_only_on_the_original_graphic() {
    let (mut s, a, b) = two_titles();
    s.execute("graphics.selectLayer", json!({"clip":a,"layers":[0]})).unwrap();
    let saved = s.call_state();
    s.set_call_context(None, None, &[a, b]).unwrap();
    assert_eq!(s.state.graphic_layers, [0], "a second selected clip does not change the target");
    s.set_call_context(None, None, &[b, a]).unwrap();
    s.execute("graphics.setText", json!({"text":"Temporary"})).unwrap();
    let layers = s.execute("graphics.list", json!({"clip":b})).unwrap();
    assert_eq!(layers["layers"][0]["text"], "Back", "the other graphic inherited layer zero");
    assert_eq!(layers["layers"][1]["text"], "Temporary", "an unselected graphic uses its front layer");
    s.restore_call_state(&saved);
    assert_eq!(s.call_state(), saved);
    s.execute("graphics.setText", json!({"text":"Restored"})).unwrap();
    assert_eq!(s.execute("graphics.list", json!({"clip":a})).unwrap()["layers"][0]["text"], "Restored");
}

#[test]
fn tab_context_temporary_time_does_not_carry_a_layer_to_the_next_title() {
    let (mut s, a, b) = two_titles();
    s.execute("timeline.select", json!({"clips":[]})).unwrap();
    s.execute("graphics.selectLayer", json!({"clip":a,"layers":[0],"keepSelection":true})).unwrap();
    let saved = s.call_state();
    assert_eq!(s.graphic_layer_owner(), Some(ClipId(a)));
    s.set_call_context(None, Some(1.0), &[]).unwrap();
    assert_eq!(s.state.graphic_layers, [0]);
    s.set_call_context(None, Some(10.0), &[]).unwrap();
    assert_eq!(crate::graphics::target_clip(&s, &Value::Null), Some(ClipId(b)));
    assert!(s.state.graphic_layers.is_empty(), "a temporary playhead change targeted a different graphic");
    s.restore_call_state(&saved);
    assert_eq!(s.call_state(), saved);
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

#[test]
fn tab_context_nesting_drops_layers_of_a_moved_graphic_without_changing_tabs() {
    let (mut s, [_, _, tab]) = three_tabs();
    s.execute("graphics.newText", json!({"text":"Title"})).unwrap();
    let clip = s.state.selection[0];
    assert_eq!(s.state.graphic_layers, [0]);
    let saved = s.call_state();
    s.execute("clip.nest", json!({"name":"Title sequence"})).unwrap();
    s.restore_call_state(&saved);
    assert_eq!(s.state.active_sequence, Some(tab));
    assert!(s.project.sequences().filter_map(|item| item.as_sequence()).any(|seq| seq.find_item(clip).is_some()));
    assert!(s.state.selection.is_empty());
    assert!(s.state.graphic_layers.is_empty(), "layer zero would target another graphic");
}

#[test]
fn tab_context_reread_distinguishes_a_moved_caption_from_a_deleted_one() {
    let (mut s, [_, other, tab]) = three_tabs();
    s.execute("caption.add", json!({"time":0,"text":"Title"})).unwrap();
    let caption = s.state.caption_selection[0];
    let saved = s.call_state();
    let project = std::sync::Arc::make_mut(&mut s.project);
    let track = project.sequence_mut(tab).unwrap().caption_tracks.pop().unwrap();
    project.sequence_mut(other).unwrap().caption_tracks.push(track);
    assert!(project.sequence(other).unwrap().find_caption(caption).is_some());
    s.validate_call_state(&saved).unwrap();
    s.restore_call_state(&saved);
    assert_eq!(s.state.active_sequence, Some(tab));
    assert!(s.state.caption_selection.is_empty());

    std::sync::Arc::make_mut(&mut s.project).sequence_mut(other).unwrap().caption_tracks.clear();
    assert!(s.validate_call_state(&saved).unwrap_err().to_string().contains("deleted selected target"));
}
