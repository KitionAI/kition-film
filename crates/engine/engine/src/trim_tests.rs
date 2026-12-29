//! Trim Monitor + dynamic (J/K/L) trimming, driven by an exact simulated clock.

use super::*;
use serde_json::json;

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    for t in ["V2", "V3", "A2", "A3"] {
        let _ = s.execute("timeline.setTrack", json!({"track": t, "syncLock": false}));
    }
    s
}

/// V1 clips as (id, start, end).
fn v1(s: &Session) -> Vec<(u64, Tick, Tick)> {
    s.active_sequence().unwrap().video_tracks[0].items.iter().map(|i| (i.id.0, i.start, i.end())).collect()
}

/// Whole frames covered by `secs` of real time at the sequence rate.
fn frames(s: &Session, secs: f64) -> i64 {
    s.sequence_rate().frame_at(Tick::from_seconds_f64(secs))
}

/// Select the cut between V1 clips 0 and 1 as `kind` (roll / ripple out of clip 0).
fn select_first_cut(s: &mut Session, kind: &str) -> (u64, Tick) {
    let c = v1(s);
    s.execute("trim.selectEditPoint", json!({"clip": c[0].0, "edge": "out", "kind": kind})).unwrap();
    (c[0].0, c[0].2)
}

#[test]
fn dynamic_replay_and_cancel_preserve_outside_project_edits() {
    for command in ["trim.tick", "trim.cancelDynamic", "trim.shuttleStop"] {
        let mut s = demo();
        select_first_cut(&mut s, "roll");
        s.execute("trim.shuttle", json!({"clock":0})).unwrap();
        s.execute("trim.tick", json!({"clock":250})).unwrap();
        // The outside edit arrives mid-gesture, on one line of changes: it follows the version the
        // project's KDM state is at once the gesture so far is written (as an import writes it).
        let mut peer = Session::default();
        peer.open_snapshot(&s.snapshot().unwrap()).unwrap();
        let version = s.version().unwrap();
        Arc::make_mut(&mut peer.project).name = "Outside edit".into();
        let outside = peer.export_changes(&version).unwrap();
        s.import_changes(&outside).unwrap();
        s.execute(command, json!({"clock":500})).unwrap();
        assert_eq!(s.project.name, "Outside edit", "{command} discarded an outside edit");
        if command == "trim.shuttleStop" {
            s.execute("edit.undo", json!({})).unwrap();
            assert_eq!(s.project.name, "Outside edit", "undo must retain the rebased project");
        }
    }
}

#[test]
fn dynamic_replay_refuses_changed_pass_material_without_losing_it() {
    let mut s = demo();
    let (clip, _) = select_first_cut(&mut s, "roll");
    s.execute("trim.shuttle", json!({"clock":0})).unwrap();
    s.execute("trim.tick", json!({"clock":250})).unwrap();
    let sequence = s.state.active_sequence.unwrap();
    let q = Arc::make_mut(&mut s.project).sequence_mut(sequence).unwrap();
    let track = q.video_tracks.first_mut().unwrap();
    track.items.iter_mut().find(|item| item.id.0 == clip).unwrap().name = "Outside name".into();
    let before = s.project.to_json();
    let error = s.execute("trim.tick", json!({"clock":500})).unwrap_err();
    assert!(error.to_string().contains("changed during"), "{error}");
    assert_eq!(s.project.to_json(), before);
    assert!(s.execute("trim.cancelDynamic", json!({})).is_err());
    assert_eq!(s.project.to_json(), before);
}

#[test]
fn dynamic_roll_forward_is_one_undo_step() {
    let mut s = demo();
    let (left, cut) = select_first_cut(&mut s, "roll");
    let rate = s.sequence_rate();
    let undo0 = s.history.undo.len();
    let journal0 = s.journal.len();
    let dur0 = s.active_sequence().unwrap().duration();
    s.execute("trim.shuttle", json!({"direction": "forward", "clock": 10000})).unwrap();
    // live: the cut moves with the clock, no history yet
    s.execute("trim.tick", json!({"clock": 10500})).unwrap();
    let mid = v1(&s).into_iter().find(|c| c.0 == left).unwrap();
    assert_eq!(mid.2, cut + rate.tick_of(frames(&s, 0.5)), "half a second of roll");
    assert_eq!(s.playhead(), mid.2, "the Program monitor follows the edit");
    assert_eq!(s.history.undo.len(), undo0, "no undo step while trimming");
    let info = s.execute("trim.monitor", json!({})).unwrap();
    assert_eq!(info["dynamic"]["offset"], json!(rate.tick_of(frames(&s, 0.5)).0), "{info}");
    assert_eq!(info["outShift"], json!(frames(&s, 0.5)));
    assert_eq!(info["inShift"], json!(frames(&s, 0.5)), "roll moves both sides");
    // K commits
    let r = s.execute("trim.shuttleStop", json!({"clock": 11000})).unwrap();
    assert_eq!(r["committed"], json!(true), "{r}");
    assert_eq!(r["offset"], json!(rate.tick_of(frames(&s, 1.0)).0));
    let after = v1(&s).into_iter().find(|c| c.0 == left).unwrap();
    assert_eq!(after.2, cut + rate.tick_of(frames(&s, 1.0)));
    assert_eq!(s.active_sequence().unwrap().duration(), dur0, "roll keeps the duration");
    assert_eq!(s.history.undo.len(), undo0 + 1, "exactly one undo step");
    assert_eq!(s.history.undo.last().unwrap().0, "Dynamic Rolling Edit");
    assert!(
        s.journal[journal0..].iter().all(|(id, _)| id.starts_with("trim.")),
        "live updates are not journaled as separate edits: {:?}",
        &s.journal[journal0..]
    );
    assert!(s.trim_play.dynamic.is_none());
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v1(&s).into_iter().find(|c| c.0 == left).unwrap().2, cut, "undo restores the cut in one step");
}

/// A call that is refused, for what it names, because nothing is selected or because of a lock, does not end
/// the trim a person plays. One that runs comes after the trim, which is a step of its own.
#[test]
fn a_refused_call_leaves_a_played_trim_running() {
    let mut s = demo();
    s.execute("caption.newTrack", json!({})).unwrap();
    let caption = s.execute("caption.add", json!({"track": "C1", "time": 0, "text": "kept"})).unwrap()["caption"].clone();
    s.execute("caption.setTrack", json!({"track": "C1", "locked": true})).unwrap();
    let item = s.execute("item.newBarsAndTone", json!({"duration": 254_016_000_000_i64})).unwrap()["item"].clone();
    let placed = s.execute("timeline.place", json!({"item": item, "track": "A3", "time": 0})).unwrap();
    let sound = ClipId(placed["clips"][0].as_u64().unwrap());
    s.execute("timeline.setTrack", json!({"track": "A3", "locked": true})).unwrap();
    s.execute("timeline.setTrack", json!({"track": "V2", "name": "Titles"})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    let redo = s.history.redo.len();
    assert!(redo > 0, "a step to redo");
    let (left, _) = select_first_cut(&mut s, "roll");
    s.execute("trim.shuttle", json!({"direction": "forward", "clock": 0})).unwrap();
    s.execute("trim.tick", json!({"clock": 500})).unwrap();
    let offset = s.trim_play.dynamic.as_ref().unwrap().offset;
    assert_eq!(offset, s.sequence_rate().tick_of(frames(&s, 0.5)), "the trim has moved the cut");
    let (project, undo, playhead, shift) = (s.project.clone(), s.history.undo.len(), s.playhead(), s.state.trim_shift);
    let selected = |s: &mut Session, clips: Vec<ClipId>, command: &str, params: Value| {
        s.state.selection = clips;
        s.execute(command, params.clone()).expect_err(command);
        assert!(Arc::ptr_eq(&s.project, &project), "{command} {params} changed the project");
        let now = (s.history.undo.len(), s.history.redo.len(), s.playhead(), s.state.trim_shift);
        assert_eq!(now, (undo, redo, playhead, shift), "{command} {params}");
        assert_eq!(s.trim_play.dynamic.as_ref().map(|trim| trim.offset), Some(offset), "{command} {params} ended the trim");
    };
    // the calls as they are made: nothing is selected
    for command in ["clip.group", "edit.cut", "clip.speedDuration", "clip.enable"] {
        selected(&mut s, vec![], command, json!({}));
    }
    // what is selected or named is on a locked track, or the whole track is locked
    selected(&mut s, vec![sound], "clip.group", json!({}));
    selected(&mut s, vec![], "clip.speedDuration", json!({"clips": [sound.0], "speed": 2.0}));
    selected(&mut s, vec![], "caption.deleteTrack", json!({"track": "C1"}));
    // what the command finds out itself while it runs: the caption is on a locked track, or there is none
    selected(&mut s, vec![], "caption.setText", json!({"caption": caption, "text": "changed"}));
    selected(&mut s, vec![], "caption.setText", json!({"caption": 999_999, "text": "changed"}));
    // the trim takes the place of what was undone before it, so there is nothing to redo
    selected(&mut s, vec![], "edit.redo", json!({}));
    // a clip named to a command that works on the selection
    for clips in [vec![], vec![ClipId(left)]] {
        for command in ["clip.group", "edit.cut"] {
            selected(&mut s, clips.clone(), command, json!({"clip": left}));
        }
    }
    let locked = s.log.entries.iter().any(|entry| entry.source == "caption.deleteTrack");
    assert!(locked, "the log keeps the refusal");
    s.state.selection = vec![ClipId(left)];
    s.execute("clip.group", json!({})).unwrap();
    assert_eq!(s.history.undo.len(), undo + 2, "the trim, then the group");
    assert!(s.trim_play.dynamic.is_none());
}

/// The trim that a refused call leaves is still one step when the person ends it.
#[test]
fn a_played_trim_is_one_step_after_a_refused_call() {
    let mut s = demo();
    let (left, _) = select_first_cut(&mut s, "roll");
    s.execute("trim.shuttle", json!({"direction": "forward", "clock": 0})).unwrap();
    s.execute("trim.tick", json!({"clock": 500})).unwrap();
    let undo = s.history.undo.len();
    for clips in [vec![], vec![ClipId(left)]] {
        s.state.selection = clips;
        for command in ["clip.group", "edit.cut"] {
            s.execute(command, json!({"clip": left})).expect_err(command);
        }
    }
    let stopped = s.execute("trim.shuttleStop", json!({"clock": 500})).unwrap();
    assert_eq!((&stopped["committed"], s.history.undo.len()), (&json!(true), undo + 1));
}

/// Undo with no step before the trim takes the trim back: it is a step once the call has settled it.
#[test]
fn undo_takes_back_a_played_trim_when_there_is_no_other_step() {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    assert!(!s.history.can_undo());
    let (left, cut) = select_first_cut(&mut s, "roll");
    s.execute("trim.shuttle", json!({"direction": "forward", "clock": 0})).unwrap();
    s.execute("trim.tick", json!({"clock": 500})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v1(&s).into_iter().find(|clip| clip.0 == left).unwrap().2, cut);
    assert!(s.trim_play.dynamic.is_none());
}

#[test]
fn pressing_l_again_doubles_speed_and_j_reverses() {
    let mut s = demo();
    let (left, cut) = select_first_cut(&mut s, "roll");
    let rate = s.sequence_rate();
    let r = s.execute("trim.shuttle", json!({"direction": "forward", "clock": 0})).unwrap();
    assert_eq!(r["speed"], json!(1.0));
    let r = s.execute("trim.shuttle", json!({"direction": "forward", "clock": 500})).unwrap();
    assert_eq!(r["speed"], json!(2.0));
    // 0.5 s at 1× + 0.5 s at 2×
    let a = frames(&s, 0.5);
    s.execute("trim.tick", json!({"clock": 1000})).unwrap();
    let expect = a + frames(&s, 1.0);
    assert_eq!(v1(&s).into_iter().find(|c| c.0 == left).unwrap().2, cut + rate.tick_of(expect));
    // J: reverse at 1×
    let r = s.execute("trim.shuttle", json!({"direction": "reverse", "clock": 1000})).unwrap();
    assert_eq!(r["speed"], json!(-1.0));
    s.execute("trim.tick", json!({"clock": 1250})).unwrap();
    let back = expect - frames(&s, 0.25);
    assert_eq!(v1(&s).into_iter().find(|c| c.0 == left).unwrap().2, cut + rate.tick_of(back));
    // slow (Shift+J / Shift+L) = quarter speed
    let r = s.execute("trim.shuttle", json!({"direction": "forward", "slow": true, "clock": 1250})).unwrap();
    assert_eq!(r["speed"], json!(0.25));
    let r = s.execute("trim.shuttleStop", json!({"clock": 2250})).unwrap();
    assert_eq!(r["offset"], json!(s.sequence_rate().tick_of(back + frames(&s, 0.25)).0));
    assert_eq!(s.history.undo.last().unwrap().0, "Dynamic Rolling Edit");
}

#[test]
fn dynamic_ripple_backward_shortens_and_stops_at_a_limit() {
    let mut s = demo();
    let (clip, end0) = select_first_cut(&mut s, "ripple");
    let rate = s.sequence_rate();
    let start0 = v1(&s)[0].1;
    let v1_end = |s: &Session| v1(s).last().unwrap().2;
    let dur0 = v1_end(&s);
    s.execute("trim.shuttle", json!({"direction": "reverse", "clock": 0})).unwrap();
    s.execute("trim.tick", json!({"clock": 250})).unwrap();
    let n = frames(&s, 0.25);
    assert_eq!(v1(&s)[0].2, end0 - rate.tick_of(n));
    assert_eq!(v1_end(&s), dur0 - rate.tick_of(n), "ripple pulls later material in");
    // keep going for a minute: the clip can't get shorter than one frame
    s.execute("trim.tick", json!({"clock": 600000})).unwrap();
    let info = s.execute("trim.monitor", json!({})).unwrap();
    assert_eq!(info["dynamic"]["atLimit"], json!(true), "{info}");
    assert_eq!(info["dynamic"]["speed"], json!(0.0));
    let c = v1(&s).into_iter().find(|c| c.0 == clip).unwrap();
    assert_eq!(c.2 - c.1, rate.frame_duration(), "held at the one-frame limit");
    assert_eq!(c.1, start0);
    let r = s.execute("trim.shuttleStop", json!({})).unwrap();
    assert_eq!(r["label"], json!("Dynamic Ripple Trim"));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v1_end(&s), dur0);
}

#[test]
fn another_command_commits_first_and_cancel_restores() {
    let mut s = demo();
    let (left, cut) = select_first_cut(&mut s, "roll");
    let undo0 = s.history.undo.len();
    s.execute("trim.shuttle", json!({"direction": "forward", "clock": 0})).unwrap();
    s.execute("trim.tick", json!({"clock": 500})).unwrap();
    // Undo mid-trim: the dynamic trim is committed, then undone as a single step
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.trim_play.dynamic.is_none());
    assert_eq!(v1(&s).into_iter().find(|c| c.0 == left).unwrap().2, cut);
    assert_eq!(s.history.undo.len(), undo0);
    assert_eq!(s.history.redo.last().unwrap().0, "Dynamic Rolling Edit");
    // Esc cancels without an undo step (and restores the counters)
    let shift0 = s.execute("trim.monitor", json!({})).unwrap()["outShift"].clone();
    s.execute("trim.shuttle", json!({"direction": "forward", "clock": 0})).unwrap();
    s.execute("trim.tick", json!({"clock": 500})).unwrap();
    assert_ne!(v1(&s).into_iter().find(|c| c.0 == left).unwrap().2, cut);
    s.execute("trim.cancelDynamic", json!({})).unwrap();
    assert_eq!(v1(&s).into_iter().find(|c| c.0 == left).unwrap().2, cut);
    assert_eq!(s.history.undo.len(), undo0);
    assert_eq!(s.execute("trim.monitor", json!({})).unwrap()["outShift"], shift0);
    // K with nothing moved commits nothing
    s.execute("trim.shuttle", json!({"direction": "forward", "clock": 0})).unwrap();
    let r = s.execute("trim.shuttleStop", json!({"clock": 0})).unwrap();
    assert_eq!(r["committed"], json!(false));
    assert_eq!(s.history.undo.len(), undo0);
}

#[test]
fn play_around_loops_preroll_to_postroll() {
    let mut s = demo();
    let (_, cut) = select_first_cut(&mut s, "roll");
    let rate = s.sequence_rate();
    s.execute("prefs.set", json!({"values": {"playback.preroll": 254_016_000_000_i64, "playback.postroll": 127_008_000_000_i64}})).unwrap();
    let r = s.execute("trim.playAround", json!({"clock": 100000})).unwrap();
    let start = rate.snap(cut - Tick::from_seconds_f64(1.0));
    let end = rate.snap(cut + Tick::from_seconds_f64(0.5));
    assert_eq!(r["start"], json!(start.0));
    assert_eq!(r["end"], json!(end.0));
    assert_eq!(s.playhead(), start);
    s.execute("trim.tick", json!({"clock": 101000})).unwrap();
    assert_eq!(s.playhead(), rate.snap(start + Tick::from_seconds_f64(1.0)));
    // loops: 1.5 s later we're back at the start + (elapsed mod length)
    let len = (end - start).seconds();
    let el = 1.75 % len;
    s.execute("trim.tick", json!({"clock": 101750})).unwrap();
    assert_eq!(s.playhead(), rate.snap(start + Tick::from_seconds_f64(el)));
    // trim buttons keep the loop running; other commands stop it
    s.execute("trim.forward", json!({})).unwrap();
    assert!(s.trim_play.around.is_some());
    s.execute("marker.add", json!({})).unwrap();
    assert!(s.trim_play.around.is_none());
    // playhead mode
    s.execute("prefs.set", json!({"key": "trim.playheadDeterminesLoop", "value": true})).unwrap();
    s.execute("playhead.set", json!({"time": (cut + rate.tick_of(48)).0})).unwrap();
    let r = s.execute("trim.playAround", json!({"clock": 0, "loop": false})).unwrap();
    assert_eq!(r["start"], json!(rate.snap(cut + rate.tick_of(48) - Tick::from_seconds_f64(1.0)).0));
    s.execute("trim.tick", json!({"clock": 5000})).unwrap();
    assert!(s.trim_play.around.is_none(), "one-shot play-around stops at the postroll");
}

#[test]
fn trim_monitor_sides_and_shift_counters() {
    let mut s = demo();
    let c = v1(&s);
    s.execute("trim.selectEditPoint", json!({"clip": c[1].0, "edge": "in", "kind": "ripple"})).unwrap();
    let info = s.execute("trim.monitor", json!({})).unwrap();
    assert_eq!(info["outgoing"]["clip"], json!(c[0].0), "{info}");
    assert_eq!(info["incoming"]["clip"], json!(c[1].0));
    assert_eq!(info["outgoing"]["time"], json!((c[0].2 - s.sequence_rate().frame_duration()).0), "outgoing shows its last frame");
    assert_eq!(info["incoming"]["time"], json!(c[1].1));
    assert_eq!(info["edge"], json!("in"));
    s.execute("prefs.set", json!({"key": "trim.largeTrimOffset", "value": 3})).unwrap();
    s.execute("trim.forwardMany", json!({})).unwrap();
    s.execute("trim.forward", json!({})).unwrap();
    let info = s.execute("trim.monitor", json!({})).unwrap();
    assert_eq!(info["inShift"], json!(4), "large offset 3 + 1: {info}");
    assert_eq!(info["outShift"], json!(0), "a ripple In trim leaves the outgoing side alone");
    // a new selection starts new counters
    s.execute("trim.selectEditPoint", json!({"clip": c[1].0, "edge": "in", "kind": "roll"})).unwrap();
    assert_eq!(s.execute("trim.monitor", json!({})).unwrap()["inShift"], json!(0));
    // Apply Default Transitions to Selection at the edit point
    let r = s.execute("trim.applyDefaultTransition", json!({})).unwrap();
    assert_eq!(r["transitions"].as_array().unwrap().len(), 1, "{r}");
    let seq = s.execute("sequence.inspect", json!({})).unwrap();
    assert!(!seq["video"][0]["transitions"].as_array().unwrap().is_empty());
}

/// Trims of several edit points are one edit: a later point that is refused takes back the earlier ones.
#[test]
fn a_refused_edit_point_leaves_the_others_untrimmed() {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 1, "audio": 0})).unwrap();
    let rate = s.sequence_rate();
    let matte = s.execute("item.newColorMatte", json!({"duration": rate.tick_of(96).0})).unwrap()["item"].clone();
    for frame in [0, 24] {
        s.execute("timeline.place", json!({"item": matte, "track": "V1", "frame": frame, "duration": rate.tick_of(24).0})).unwrap();
    }
    s.execute("caption.newTrack", json!({})).unwrap();
    s.execute("caption.add", json!({"track": "C1", "time": rate.tick_of(44).0, "duration": rate.tick_of(4).0, "text": "End"})).unwrap();
    for (n, clip) in v1(&s).into_iter().enumerate() {
        s.execute("trim.selectEditPoint", json!({"clip": clip.0, "edge": "out", "kind": "ripple", "add": n > 0})).unwrap();
    }
    assert_eq!(s.state.edit_points.len(), 2);
    let (before, undo, shift) = (s.project.clone(), s.history.undo.len(), s.state.trim_shift);
    // The first ripple moves the caption to 40, where the second would have to delete it.
    let refused = s.execute("trim.nudge", json!({"frames": -4})).unwrap_err();
    assert!(refused.to_string().contains("C1"), "{refused}");
    assert_eq!(s.project, before, "the first edit point stayed trimmed");
    assert_eq!((s.history.undo.len(), s.state.trim_shift), (undo, shift));
    // Without the caption in the way both trim, as one step.
    s.execute("caption.setTrack", json!({"track": "C1", "syncLock": false})).unwrap();
    s.execute("trim.nudge", json!({"frames": -4})).unwrap();
    assert_eq!(v1(&s).iter().map(|c| (c.1, c.2)).collect::<Vec<_>>(), [(rate.tick_of(0), rate.tick_of(20)), (rate.tick_of(20), rate.tick_of(40))]);
}
