//! Editing with nested sequences: the nest toggle ("Insert and overwrite sequences as nests or
//! individual clips"), a sequence as a source, Match Frame on a nest, and Reveal in Project.

use super::*;
use kition_film_project::{TrackItem, TrackKind};
use kition_media_time::TimeRange;
use serde_json::json;

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

fn clips(s: &Session, kind: TrackKind, idx: usize) -> Vec<TrackItem> {
    s.active_sequence().unwrap().tracks(kind)[idx].items.clone()
}

/// A subsequence of the first three V1 clips of the demo (with their sound and the transitions
/// between them), and a new empty sequence, which is left active.
fn source_and_empty(s: &mut Session) -> (ItemId, ItemId) {
    let v1: Vec<u64> = clips(s, TrackKind::Video, 0).iter().take(3).map(|c| c.id.0).collect();
    s.execute("timeline.select", json!({"clips": v1})).unwrap();
    let source = ItemId(s.execute("sequence.makeSubsequence", json!({"name": "Source"})).unwrap()["sequence"].as_u64().unwrap());
    let empty = ItemId(s.execute("sequence.new", json!({"name": "Target"})).unwrap()["sequence"].as_u64().unwrap());
    s.execute("sequence.open", json!({"id": empty.0})).unwrap();
    (source, empty)
}

#[test]
fn the_nest_toggle_is_on_by_default_and_can_be_set() {
    let mut s = demo();
    assert!(!s.state.sequences_as_clips);
    assert_eq!(s.execute("sequence.nestSequences", json!({})).unwrap()["nest"], false);
    assert!(s.state.sequences_as_clips);
    assert_eq!(s.execute("sequence.nestSequences", json!({})).unwrap()["nest"], true);
    assert_eq!(s.execute("sequence.nestSequences", json!({"on": false})).unwrap()["nest"], false);
    assert_eq!(s.execute("sequence.nestSequences", json!({"on": false})).unwrap()["nest"], false);
    assert!(s.state.sequences_as_clips);
}

#[test]
fn with_the_toggle_on_a_sequence_edits_in_as_one_nest() {
    let mut s = demo();
    let (source, _) = source_and_empty(&mut s);
    let r = s.execute("timeline.place", json!({"item": source.0, "time": 0})).unwrap();
    assert_eq!(r["clips"].as_array().unwrap().len(), 2, "one picture and one sound clip");
    let v1 = clips(&s, TrackKind::Video, 0);
    assert_eq!(v1.len(), 1);
    assert_eq!(v1[0].item, source);
}

#[test]
fn with_the_toggle_off_a_sequence_edits_in_as_its_clips_with_their_transitions() {
    let mut s = demo();
    let (source, _) = source_and_empty(&mut s);
    let src = s.project.sequence(source).unwrap().clone();
    let (src_v, src_a) = (src.video_tracks[0].clone(), src.audio_tracks[0].clone());
    assert!(src_v.items.len() == 3 && !src_v.transitions.is_empty(), "the source has transitions to carry");
    s.execute("sequence.nestSequences", json!({"on": false})).unwrap();
    let undo = s.history.undo.len();
    let at = s.sequence_rate().tick_of(48);
    s.execute("timeline.place", json!({"item": source.0, "time": at.0})).unwrap();
    assert_eq!(s.history.undo.len(), undo + 1, "one undo step");
    let q = s.active_sequence().unwrap();
    q.check().unwrap();
    let (v, a) = (&q.video_tracks[0], &q.audio_tracks[0]);
    // the same clips, at the same places from `at`, as copies with ids of their own
    assert_eq!(v.items.len(), 3);
    for (new, old) in v.items.iter().zip(&src_v.items).chain(a.items.iter().zip(&src_a.items)) {
        assert_eq!((new.item, new.start, new.duration, new.source_in), (old.item, old.start + at, old.duration, old.source_in));
        assert_ne!(new.id, old.id);
    }
    assert!(v.items.iter().all(|i| s.project.sequence(i.item).is_none()), "no nest");
    // picture and sound stay linked pair by pair, with links of their own
    for (pic, snd) in v.items.iter().zip(&a.items) {
        assert!(pic.link.is_some() && pic.link == snd.link);
    }
    assert!(v.items.iter().zip(&src_v.items).all(|(n, o)| n.link != o.link));
    // the transitions came along, between the copies
    assert_eq!((v.transitions.len(), a.transitions.len()), (src_v.transitions.len(), src_a.transitions.len()));
    for (new, old) in v.transitions.iter().zip(&src_v.transitions) {
        assert_eq!((new.start, new.duration), (old.start + at, old.duration));
        assert!(new.id != old.id && new.from.is_none_or(|c| v.item(c).is_some()) && new.to.is_none_or(|c| v.item(c).is_some()));
    }
    // the copies are what is selected, and the source sequence is untouched
    assert_eq!(s.state.selection.len(), v.items.len() + a.items.len());
    assert_eq!(s.project.sequence(source).unwrap(), &src);
}

#[test]
fn source_tracks_with_clips_go_to_consecutive_tracks_and_missing_tracks_are_added() {
    let mut s = demo();
    let (source, target) = source_and_empty(&mut s);
    // in the source, put the third clip's picture on V3 (V2 stays empty)
    s.execute("sequence.open", json!({"id": source.0})).unwrap();
    let third = clips(&s, TrackKind::Video, 0)[2].clone();
    s.execute("timeline.move", json!({"moves": [{"clip": third.id.0, "track": "V3", "time": third.start.0}], "linked": false})).unwrap();
    assert_eq!(s.active_sequence().unwrap().video_tracks[2].items.len(), 1);
    s.execute("sequence.open", json!({"id": target.0})).unwrap();
    s.execute("sequence.nestSequences", json!({"on": false})).unwrap();
    // dropped on V1: source V1 and V3 land on V1 and V2
    s.execute("timeline.place", json!({"item": source.0, "track": "V1", "time": 0})).unwrap();
    let q = s.active_sequence().unwrap();
    assert_eq!((q.video_tracks[0].items.len(), q.video_tracks[1].items.len(), q.video_tracks[2].items.len()), (2, 1, 0));
    assert_eq!(q.video_tracks[1].items[0].item, third.item);
    // dropped on the top track, V3: the second lane needs a V4, which is added
    assert_eq!(q.video_tracks.len(), 3);
    s.execute("timeline.place", json!({"item": source.0, "track": "V3", "time": 15240960000000_i64})).unwrap();
    let q = s.active_sequence().unwrap();
    q.check().unwrap();
    assert_eq!(q.video_tracks.len(), 4);
    assert_eq!((q.video_tracks[2].items.len(), q.video_tracks[3].items.len()), (2, 1));
    assert_eq!(q.video_tracks[3].name, "Video 4");
    // one undo removes the clips and the track again
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.active_sequence().unwrap().video_tracks.len(), 3);
}

#[test]
fn from_the_source_monitor_the_marked_part_of_a_sequence_is_edited_in() {
    let mut s = demo();
    let (source, _) = source_and_empty(&mut s);
    let rate = s.sequence_rate();
    let src_v = s.project.sequence(source).unwrap().video_tracks[0].clone();
    // In inside the first clip, Out inside the second
    let (mark_in, mark_out) = (src_v.items[0].start + rate.tick_of(12), src_v.items[1].start + rate.tick_of(23));
    s.execute("source.open", json!({"id": source.0})).unwrap();
    s.execute("project.setMarks", json!({"id": source.0, "markIn": mark_in.0, "markOut": mark_out.0})).unwrap();
    let marked = TimeRange::from_bounds(mark_in, mark_out + rate.frame_duration());

    // as a nest: one clip showing that part of the sequence
    s.execute("source.overwrite", json!({})).unwrap();
    let nest = clips(&s, TrackKind::Video, 0)[0].clone();
    assert_eq!((nest.item, nest.source_in, nest.duration), (source, marked.start, marked.duration));
    s.execute("edit.undo", json!({})).unwrap();

    // as clips: the two clips the marks cut through, trimmed to them
    s.execute("sequence.nestSequences", json!({"on": false})).unwrap();
    s.set_playhead(Tick::ZERO);
    s.execute("source.overwrite", json!({})).unwrap();
    let v = clips(&s, TrackKind::Video, 0);
    assert_eq!(v.len(), 2);
    assert_eq!((v[0].start, v[0].source_in), (Tick::ZERO, src_v.items[0].source_in + rate.tick_of(12)));
    assert_eq!(v[0].end(), v[1].start);
    assert_eq!(v[1].end(), marked.duration);
    assert_eq!(v[1].source_in, src_v.items[1].source_in);
    s.active_sequence().unwrap().check().unwrap();
}

#[test]
fn a_sequence_can_be_edited_into_itself_as_clips_but_not_as_a_nest() {
    let mut s = demo();
    let main = s.state.active_sequence.unwrap();
    let before = clips(&s, TrackKind::Video, 0).len();
    assert!(s.execute("timeline.place", json!({"item": main.0, "time": 30481920000000_i64})).is_err());
    s.execute("sequence.nestSequences", json!({"on": false})).unwrap();
    s.execute("timeline.place", json!({"item": main.0, "time": 30481920000000_i64})).expect("its clips are just clips");
    assert_eq!(clips(&s, TrackKind::Video, 0).len(), before * 2);
    assert_eq!(s.project.nest_cycle(), None);
}

#[test]
fn match_frame_on_a_nest_loads_the_nested_sequence_at_the_frame_it_shows() {
    let mut s = demo();
    let rate = s.sequence_rate();
    let v = clips(&s, TrackKind::Video, 0)[1].id;
    s.execute("timeline.select", json!({"clips": [v.0]})).unwrap();
    let r = s.execute("clip.nest", json!({"name": "Inner"})).unwrap();
    let (nested, nest) = (ItemId(r["sequence"].as_u64().unwrap()), ClipId(r["clips"][0].as_u64().unwrap()));
    let clip = |s: &Session| s.active_sequence().unwrap().find_item(nest).unwrap().1.clone();
    // plain: 9 frames into the nest is 9 frames into its sequence
    s.set_playhead(clip(&s).start + rate.tick_of(9));
    s.execute("sequence.matchFrame", json!({})).unwrap();
    assert_eq!((s.state.source_item, s.state.source_playhead), (Some(nested), rate.tick_of(9)));
    // trimmed in by 5 frames: the same timeline frame now shows frame 9 still, 4 frames into the clip
    s.execute("timeline.trim", json!({"clip": nest.0, "edge": "in", "delta": s.sequence_rate().tick_of(5).0})).unwrap();
    s.set_playhead(clip(&s).start + rate.tick_of(4));
    s.execute("sequence.matchFrame", json!({})).unwrap();
    assert_eq!(s.state.source_playhead, rate.tick_of(9));
    // at double speed, 4 frames in is 8 frames further into the sequence
    s.execute("timeline.select", json!({"clips": [nest.0]})).unwrap();
    s.execute("clip.speedDuration", json!({"speed": 2.0})).unwrap();
    s.set_playhead(clip(&s).start + rate.tick_of(4));
    s.execute("sequence.matchFrame", json!({})).unwrap();
    assert_eq!((s.state.source_item, s.state.source_playhead), (Some(nested), rate.tick_of(5 + 8)));
}

#[test]
fn reveal_in_project_selects_the_clips_item_and_asks_the_ui_to_show_it() {
    let mut s = demo();
    let v1 = clips(&s, TrackKind::Video, 0);
    s.drain_events();
    // the selected clip
    s.execute("timeline.select", json!({"clips": [v1[2].id.0]})).unwrap();
    assert_eq!(s.execute("clip.revealInProject", json!({})).unwrap()["item"], v1[2].item.0);
    assert_eq!(s.state.project_selection, vec![v1[2].item]);
    assert!(s.drain_events().iter().any(|e| matches!(e, Event::RevealInProject(i) if *i == v1[2].item)));
    // a named clip
    s.execute("clip.revealInProject", json!({"clip": v1[0].id.0})).unwrap();
    assert_eq!(s.state.project_selection, vec![v1[0].item]);
    // nothing selected: the clip under the playhead on a targeted track
    s.execute("timeline.select", json!({"clips": []})).unwrap();
    s.set_playhead(v1[3].start + Tick(v1[3].duration.0 / 2));
    s.execute("clip.revealInProject", json!({})).unwrap();
    assert_eq!(s.state.project_selection, vec![v1[3].item]);
    // the sequence in the Timeline
    let main = s.state.active_sequence.unwrap();
    s.execute("sequence.revealInProject", json!({})).unwrap();
    assert_eq!(s.state.project_selection, vec![main]);
    assert!(s.drain_events().iter().any(|e| matches!(e, Event::RevealInProject(i) if *i == main)));
}

#[test]
fn mark_in_and_out_in_the_source_monitor_mark_a_sequence_like_a_clip() {
    // marks on a sequence loaded in the Source Monitor used to be dropped silently
    let mut s = demo();
    let (source, _) = source_and_empty(&mut s);
    let rate = s.sequence_rate();
    s.execute("source.open", json!({"id": source.0})).unwrap();
    s.execute("marker.markIn", json!({"target": "source", "time": rate.tick_of(10).0})).unwrap();
    s.execute("marker.markOut", json!({"target": "source", "time": rate.tick_of(40).0})).unwrap();
    let q = s.project.sequence(source).unwrap();
    assert_eq!((q.mark_in, q.mark_out), (Some(rate.tick_of(10)), Some(rate.tick_of(40))));
    // and can be cleared again
    s.execute("project.setMarks", json!({"id": source.0, "markIn": null, "markOut": null})).unwrap();
    let q = s.project.sequence(source).unwrap();
    assert_eq!((q.mark_in, q.mark_out), (None, None));
}

const SECOND: i64 = kition_media_time::TICKS_PER_SECOND;

/// A new sequence of `video` video tracks and one audio track, which is left active.
fn new_sequence(s: &mut Session, fps: u32, video: u32) -> ItemId {
    let made = s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": fps, "video": video, "audio": 1})).unwrap();
    ItemId(made["sequence"].as_u64().unwrap())
}

/// Placed on the first tracks with room, a sequence whose clips have none goes as one clip, on tracks
/// with room for that one. Its picture had none, so it went as one clip, whose sound overwrote A1: the
/// audio track of the source has no clip, so no audio track had been looked at.
#[test]
fn a_sequence_that_goes_as_one_clip_for_want_of_room_overwrites_nothing() {
    let mut s = Session::default();
    let bars = s.execute("item.newBarsAndTone", json!({"duration": SECOND})).unwrap()["item"].clone();
    let source = new_sequence(&mut s, 24, 1);
    s.execute("timeline.place", json!({"item": bars, "track": "V1", "audio": false, "time": 0})).unwrap();
    new_sequence(&mut s, 24, 1);
    s.execute("timeline.place", json!({"item": bars, "track": "V1", "audioTrack": "A1", "time": 0})).unwrap();
    let before = s.active_sequence().unwrap().clone();
    s.execute("sequence.nestSequences", json!({"on": false})).unwrap();

    let place = json!({"item": source.0, "track": "auto", "audioTrack": "auto", "time": 0});
    let placed = s.execute("timeline.place", place.clone()).unwrap();
    assert_eq!((&placed["track"], &placed["audioTrack"]), (&json!("V2"), &json!("A2")));
    assert_eq!(clips(&s, TrackKind::Video, 0), before.video_tracks[0].items, "the picture that was there");
    assert_eq!(clips(&s, TrackKind::Audio, 0), before.audio_tracks[0].items, "the sound that was there");
    assert_eq!((clips(&s, TrackKind::Video, 1)[0].item, clips(&s, TrackKind::Audio, 1)[0].item), (source, source));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.active_sequence().unwrap(), &before, "one undo step");

    // With room for the picture it goes as its clips, and no audio track is taken or added.
    s.execute("sequence.addTracks", json!({"video": 1})).unwrap();
    let placed = s.execute("timeline.place", place).unwrap();
    assert_eq!((&placed["track"], &placed["audioTrack"]), (&json!("V2"), &json!(null)));
    assert_eq!(clips(&s, TrackKind::Video, 1)[0].item.0, bars);
    let q = s.active_sequence().unwrap();
    assert_eq!((q.audio_tracks.len(), &q.audio_tracks[0].items), (1, &before.audio_tracks[0].items));
}

/// The clips of a sequence keep their lengths, whole frames of its own rate, so that is the room they
/// need: three frames of 60 fps are longer than the one frame of 24 fps they round to, and the end of
/// them overwrote the start of the clip after that frame.
#[test]
fn the_clips_of_a_sequence_of_another_rate_go_where_all_of_each_has_room() {
    let mut s = Session::default();
    let matte = s.execute("item.newColorMatte", json!({"color": {"rgb": "#0000FF"}, "duration": SECOND})).unwrap()["item"].clone();
    let source = new_sequence(&mut s, 60, 1);
    let length = FrameRate::FPS_60.tick_of(3);
    s.execute("timeline.place", json!({"item": matte, "track": "V1", "time": 0, "duration": length.0})).unwrap();
    new_sequence(&mut s, 24, 2);
    s.execute("timeline.place", json!({"item": matte, "track": "V1", "frame": 1})).unwrap();
    let before = clips(&s, TrackKind::Video, 0);
    s.execute("sequence.nestSequences", json!({"on": false})).unwrap();

    let placed = s.execute("timeline.place", json!({"item": source.0, "track": "auto", "audio": false, "time": 0})).unwrap();
    assert_eq!(clips(&s, TrackKind::Video, 0), before, "the clip that was there is whole");
    assert_eq!(placed["track"], "V2");
    let v2 = clips(&s, TrackKind::Video, 1);
    assert_eq!((v2.len(), v2[0].start, v2[0].duration, json!(v2[0].item.0)), (1, Tick::ZERO, length, matte));
}

/// A sequence of `video` pictures and as many sounds, all of two seconds from 0, one on each track; the
/// picture of the last track is two shots with a dissolve between them. It is left active.
fn layered(s: &mut Session, video: u32) -> ItemId {
    let made = s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": video, "audio": video})).unwrap();
    let matte = s.execute("item.newColorMatte", json!({"color": {"rgb": "#0000FF"}, "duration": 2 * SECOND})).unwrap()["item"].clone();
    let sound = s.execute("item.newBarsAndTone", json!({"duration": 2 * SECOND})).unwrap()["item"].clone();
    for n in 1..=video {
        s.execute("timeline.place", json!({"item": sound, "track": format!("A{n}"), "time": 0})).unwrap();
        s.execute("timeline.place", json!({"item": matte, "track": format!("V{n}"), "time": 0})).unwrap();
    }
    let last = format!("V{video}");
    s.execute("timeline.razor", json!({"track": last, "time": SECOND})).unwrap();
    let cut = clips(s, TrackKind::Video, video as usize - 1)[1].id.0;
    s.execute("sequence.applyVideoTransition", json!({"clip": cut, "edge": "in", "duration": SECOND / 2})).unwrap();
    ItemId(made["sequence"].as_u64().unwrap())
}

/// The starts (in seconds) of the clips on every track of a kind.
fn starts(s: &Session, kind: TrackKind) -> Vec<Vec<i64>> {
    let seconds = |t: &kition_film_project::Track| t.items.iter().map(|clip| clip.start.0 / SECOND).collect();
    s.active_sequence().unwrap().tracks(kind).iter().map(seconds).collect()
}

/// A sequence placed as its clips on a chosen track overwrites that track alone. Its further pictures go on
/// the next tracks above that have room for them, and its further sounds below, in their own order and with
/// their transitions; the title and the voice-over on the tracks next to the chosen ones stay.
#[test]
fn the_further_tracks_of_a_sequence_placed_as_clips_clear_nothing() {
    let mut s = Session::default();
    let source = layered(&mut s, 2);
    new_sequence(&mut s, 24, 3);
    s.execute("sequence.addTracks", json!({"video": 0, "audio": 1})).unwrap();
    let shot = s.execute("item.newBarsAndTone", json!({"duration": 10 * SECOND})).unwrap()["item"].clone();
    s.execute("timeline.place", json!({"item": shot, "track": "V1", "audioTrack": "A1", "time": 0})).unwrap();
    s.execute("timeline.place", json!({"item": shot, "track": "V2", "audioTrack": "A2", "time": 0})).unwrap();
    let before = s.active_sequence().unwrap().clone();
    s.execute("sequence.nestSequences", json!({"on": false})).unwrap();
    let place = |s: &mut Session, second: i64| {
        s.execute("timeline.place", json!({"item": source.0, "track": "V1", "audioTrack": "A1", "time": second * SECOND})).unwrap();
        s.active_sequence().unwrap().check().unwrap();
    };

    place(&mut s, 4);
    assert_eq!(starts(&s, TrackKind::Video), [vec![0, 4, 6], vec![0], vec![4, 5]], "past the title on V2");
    assert_eq!(starts(&s, TrackKind::Audio), [vec![0, 4, 6], vec![0], vec![4]], "past the voice-over on A2, on a new track");
    let q = s.active_sequence().unwrap();
    assert_eq!((&q.video_tracks[1], &q.audio_tracks[1]), (&before.video_tracks[1], &before.audio_tracks[1]), "what was there is whole");
    let (track, dissolve) = (&q.video_tracks[2], &q.video_tracks[2].transitions[0]);
    assert_eq!((dissolve.from, dissolve.to), (Some(track.items[0].id), Some(track.items[1].id)), "with its dissolve");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.active_sequence().unwrap(), &before, "one undo step");

    place(&mut s, 10);
    assert_eq!(starts(&s, TrackKind::Video), [vec![0, 10], vec![0, 10, 11], vec![]], "side by side where there is room");
    assert_eq!(starts(&s, TrackKind::Audio), [vec![0, 10], vec![0, 10]]);
    s.execute("edit.undo", json!({})).unwrap();

    s.execute("timeline.setTrack", json!({"track": "V3", "locked": true})).unwrap();
    place(&mut s, 4);
    assert_eq!(starts(&s, TrackKind::Video), [vec![0, 4, 6], vec![0], vec![], vec![4, 5]], "on a new track when none above has room");
    s.execute("edit.undo", json!({})).unwrap();

    // An insert opens its gap on the tracks it goes on, so it needs no other ones.
    s.execute("timeline.place", json!({"item": source.0, "track": "V1", "audioTrack": "A1", "time": 4 * SECOND, "insert": true})).unwrap();
    assert_eq!(starts(&s, TrackKind::Video), [vec![0, 4, 6], vec![0, 4, 5, 6], vec![]]);
    assert_eq!(s.active_sequence().unwrap().video_tracks[1].items.last().unwrap().end().0, 12 * SECOND, "the title goes on after it");
}

/// The start and the end (in frames of 24 a second) of each clip of the track at `idx`, and of its
/// transitions with the places of the two clips they join.
type Layout = (Vec<(i64, i64)>, Vec<(i64, i64, usize, usize)>);

fn layout(s: &Session, kind: TrackKind, idx: usize) -> Layout {
    let rate = FrameRate::FPS_24;
    let track = &s.active_sequence().unwrap().tracks(kind)[idx];
    let on = |start: Tick, end: Tick| {
        assert_eq!((rate.snap(start), rate.snap(end)), (start, end), "whole frames");
        (rate.frame_at(start), rate.frame_at(end))
    };
    let place = |id: Option<ClipId>| track.items.iter().position(|clip| Some(clip.id) == id).unwrap();
    let transitions = track.transitions.iter().map(|t| {
        let (start, end) = on(t.start, t.end());
        (start, end, place(t.from), place(t.to))
    });
    let mut transitions: Vec<_> = transitions.collect();
    transitions.sort_unstable();
    (track.items.iter().map(|clip| on(clip.start, clip.end())).collect(), transitions)
}

/// A sequence of one picture track and one sound with a title on V2 and a voice-over on A2 for the first
/// second, and two empty tracks of each kind past them. It is left active.
fn titled(s: &mut Session) {
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 24, "video": 4, "audio": 4})).unwrap();
    let shot = s.execute("item.newBarsAndTone", json!({"duration": SECOND})).unwrap()["item"].clone();
    s.execute("timeline.place", json!({"item": shot, "track": "V2", "audioTrack": "A2", "time": 0})).unwrap();
}

/// Sequences set in a row as their clips overlap for the transitions on every track they share: their
/// tracks are the ones with room for all of the row, so none of them is joined to a title that was there,
/// and the dissolves inside a sequence stay as they are.
#[test]
fn sequences_placed_in_a_row_as_clips_keep_to_their_tracks() {
    for method in ["insert", "overwrite"] {
        let mut s = Session::default();
        let sources = [layered(&mut s, 2), layered(&mut s, 2)];
        titled(&mut s);
        s.execute("sequence.nestSequences", json!({"on": false})).unwrap();
        s.execute("playhead.set", json!({"time": 0})).unwrap();
        let row = json!({"items": [sources[0].0, sources[1].0], "ordering": "selection", "method": method, "overlap": SECOND});
        let answer = s.execute("clip.automateToSequence", row).unwrap();
        assert_eq!(answer["transitions"], 4, "{method}: one on each track the two share");
        s.active_sequence().unwrap().check().unwrap();
        // The joint of the two at 1 s, over the second they overlap; and the second one's own dissolve at 2 s.
        let (joined, upper) =
            ((vec![(0, 24), (24, 72)], vec![(12, 36, 0, 1)]), (vec![(0, 24), (24, 48), (48, 72)], vec![(12, 36, 0, 1), (42, 54, 1, 2)]));
        assert_eq!((layout(&s, TrackKind::Video, 0), layout(&s, TrackKind::Audio, 0)), (joined.clone(), joined.clone()), "{method}");
        let title = (vec![(0, 24)], vec![]);
        if method == "overwrite" {
            assert_eq!((layout(&s, TrackKind::Video, 1), layout(&s, TrackKind::Audio, 1)), (title.clone(), title), "past the title");
            assert_eq!((layout(&s, TrackKind::Video, 2), layout(&s, TrackKind::Audio, 2)), (upper, joined), "both on the next track");
        } else {
            let moved = |mut row: Layout| {
                row.0.push((72, 96));
                row
            };
            assert_eq!((layout(&s, TrackKind::Video, 1), layout(&s, TrackKind::Audio, 1)), (moved(upper), moved(joined)), "before the title");
        }
    }
}

/// A sequence in a row whose further picture goes on the track of a title, right after it, is not joined to
/// that title: the default transition is between two clips of the row.
#[test]
fn a_row_of_sequences_is_not_joined_to_the_title_before_it() {
    let mut s = Session::default();
    let sources = [layered(&mut s, 1), layered(&mut s, 2)];
    titled(&mut s);
    s.execute("sequence.nestSequences", json!({"on": false})).unwrap();
    s.execute("playhead.set", json!({"time": 0})).unwrap();
    let row = json!({"items": [sources[0].0, sources[1].0], "ordering": "selection", "method": "overwrite", "overlap": SECOND});
    let answer = s.execute("clip.automateToSequence", row).unwrap();
    assert_eq!(answer["transitions"], 2, "a picture and a sound");
    assert_eq!(layout(&s, TrackKind::Video, 0), (vec![(0, 24), (24, 72)], vec![(12, 36, 0, 1)]));
    assert_eq!(layout(&s, TrackKind::Video, 1), (vec![(0, 24), (24, 48), (48, 72)], vec![(42, 54, 1, 2)]), "its own dissolve alone");
    assert_eq!(layout(&s, TrackKind::Audio, 1), (vec![(0, 24), (24, 72)], vec![]));
}

/// The first source of a row has one layer and the second has two: past the first tracks nothing of the row
/// ends where the second begins, so its upper picture and its second sound begin without a transition.
#[test]
fn a_row_is_joined_only_where_two_of_its_clips_meet() {
    for method in ["insert", "overwrite"] {
        let mut s = Session::default();
        let sources = [layered(&mut s, 1), layered(&mut s, 2)];
        new_sequence(&mut s, 24, 2);
        s.execute("sequence.addTracks", json!({"video": 0, "audio": 1})).unwrap();
        s.execute("sequence.nestSequences", json!({"on": false})).unwrap();
        s.execute("playhead.set", json!({"time": 0})).unwrap();
        let row = json!({"items": [sources[0].0, sources[1].0], "ordering": "selection", "method": method, "overlap": SECOND});
        let answer = s.execute("clip.automateToSequence", row).unwrap();
        assert_eq!(answer["transitions"], 2, "{method}: the picture and the sound the two share");
        let q = s.active_sequence().unwrap();
        assert!(q.all_tracks().flat_map(|t| &t.transitions).all(|t| t.from.is_some() && t.to.is_some()), "{method}: none has one side alone");
        let joined = (vec![(0, 24), (24, 72)], vec![(12, 36, 0, 1)]);
        assert_eq!((layout(&s, TrackKind::Video, 0), layout(&s, TrackKind::Audio, 0)), (joined.clone(), joined), "{method}");
        assert_eq!(layout(&s, TrackKind::Video, 1), (vec![(24, 48), (48, 72)], vec![(42, 54, 0, 1)]), "{method}: its own dissolve alone");
        assert_eq!(layout(&s, TrackKind::Audio, 1), (vec![(24, 72)], vec![]), "{method}");
    }
}

/// Three sequences in a row, the one in the middle with one layer less: the clips of the first and the last
/// touch on the upper track, but what follows the first is the second. They are not joined.
#[test]
fn a_row_joins_a_sequence_only_to_the_one_before_it() {
    let mut s = Session::default();
    let sources = [layered(&mut s, 2), layered(&mut s, 1), layered(&mut s, 2)];
    new_sequence(&mut s, 24, 2);
    s.execute("sequence.addTracks", json!({"video": 0, "audio": 1})).unwrap();
    s.execute("sequence.nestSequences", json!({"on": false})).unwrap();
    s.execute("playhead.set", json!({"time": 0})).unwrap();
    let row = json!({"items": sources.map(|item| item.0), "ordering": "selection", "method": "overwrite", "overlap": SECOND});
    let answer = s.execute("clip.automateToSequence", row).unwrap();
    assert_eq!(answer["starts"], json!([0, SECOND, 2 * SECOND]));
    assert_eq!(answer["transitions"], 4, "two pictures and two sounds");
    let own = |start: i64| (start + 18, start + 30);
    let (first, last) = (own(0), own(48));
    let upper = (vec![(0, 24), (24, 48), (48, 72), (72, 96)], vec![(first.0, first.1, 0, 1), (last.0, last.1, 2, 3)]);
    assert_eq!(layout(&s, TrackKind::Video, 1), upper, "the dissolves they bring along alone");
    assert_eq!(layout(&s, TrackKind::Audio, 1), (vec![(0, 48), (48, 96)], vec![]));
}

/// A sequence that begins with a fade of its own keeps it where the row joins it to the one before.
#[test]
fn a_row_keeps_the_fade_a_sequence_begins_with() {
    let mut s = Session::default();
    let sources = [layered(&mut s, 1), layered(&mut s, 1)];
    let first = clips(&s, TrackKind::Video, 0)[0].id.0;
    s.execute("sequence.applyVideoTransition", json!({"clip": first, "edge": "in", "duration": SECOND / 4})).unwrap();
    new_sequence(&mut s, 24, 1);
    s.execute("sequence.nestSequences", json!({"on": false})).unwrap();
    s.execute("playhead.set", json!({"time": 0})).unwrap();
    let row = json!({"items": [sources[0].0, sources[1].0], "ordering": "selection", "method": "overwrite", "overlap": SECOND});
    let answer = s.execute("clip.automateToSequence", row).unwrap();
    assert_eq!(answer["transitions"], 1, "the sounds are joined");
    let track = &s.active_sequence().unwrap().video_tracks[0];
    let begins = Some(track.items[1].id);
    let at_it: Vec<_> = track.transitions.iter().filter(|t| t.to == begins).map(|t| (t.from, t.start.0, t.duration.0)).collect();
    assert_eq!(at_it, [(None, SECOND, SECOND / 4)]);
}

/// Fills the sequence to the most tracks of `kind` it can have, all but the first locked.
fn fill(s: &mut Session, kind: TrackKind) {
    s.edit("Tracks", |p, st| {
        let first = p.next_id;
        p.next_id += 1000;
        let tracks = p.sequence_mut(st.active_sequence.unwrap()).unwrap().tracks_mut(kind);
        for n in tracks.len()..crate::sequence_tools::MAX_TRACKS {
            let mut track = kition_film_project::Track::new(kition_film_project::TrackId(first + n as u64), kind, format!("Track {n}"));
            track.locked = true;
            tracks.push(track);
        }
        Ok(())
    })
    .unwrap();
}

/// Everything a row needs is known before its first edit: a row whose second sequence needs one track too
/// many, or a locked one, is refused for that. The project has no room for another edit, so one that was
/// tried would be refused for its ids instead.
#[test]
fn a_row_is_refused_before_its_first_edit() {
    let row = |sources: &[ItemId; 2], method: &str, placement: &str| json!({"items": [sources[0].0, sources[1].0], "ordering": "selection", "method": method, "placement": placement});
    let refused = |s: &mut Session, row: serde_json::Value| {
        std::sync::Arc::make_mut(&mut s.project).next_id = kition_film_project::MAX_TOOL_ID + 1;
        let tried = s.execute("marker.add", json!({"time": 0})).unwrap_err().to_string();
        assert!(tried.contains("id space exhausted"), "{tried}");
        let project = s.project.clone();
        let refused = s.execute("clip.automateToSequence", row).unwrap_err().to_string();
        assert!(std::sync::Arc::ptr_eq(&s.project, &project), "nothing is placed");
        refused
    };
    for (kind, word) in [(TrackKind::Video, "video"), (TrackKind::Audio, "audio")] {
        for method in ["insert", "overwrite"] {
            let mut s = Session::default();
            let sources = [layered(&mut s, 1), layered(&mut s, 2)];
            new_sequence(&mut s, 24, 1);
            fill(&mut s, kind);
            s.execute("sequence.nestSequences", json!({"on": false})).unwrap();
            let refused = refused(&mut s, row(&sources, method, "sequentially"));
            assert!(refused.contains(&format!("at most 999 {word} tracks")), "{method}: {refused}");
        }
    }
    // An insert at each marker goes on consecutive tracks, and V2 is locked.
    let mut s = Session::default();
    let sources = [layered(&mut s, 1), layered(&mut s, 2)];
    new_sequence(&mut s, 24, 2);
    for second in [0, 4] {
        s.execute("marker.add", json!({"time": second * SECOND})).unwrap();
    }
    s.execute("timeline.setTrack", json!({"track": "V2", "locked": true})).unwrap();
    s.execute("sequence.nestSequences", json!({"on": false})).unwrap();
    let refused = refused(&mut s, row(&sources, "insert", "unnumberedMarkers"));
    assert!(refused.contains("track is locked"), "{refused}");
}

/// A row with a source that has nothing for the tracks it could go on is refused before its first edit, as
/// that source alone is: a matte when pictures are left out, and a sequence without a clip.
#[test]
fn a_row_with_a_source_for_no_track_is_refused_before_its_first_edit() {
    for method in ["insert", "overwrite"] {
        for as_clips in [false, true] {
            let mut s = Session::default();
            let empty = new_sequence(&mut s, 24, 1);
            new_sequence(&mut s, 24, 1);
            let item = |s: &mut Session, command: &str, p: serde_json::Value| s.execute(command, p).unwrap()["item"].as_u64().unwrap();
            let bars = item(&mut s, "item.newBarsAndTone", json!({"duration": SECOND}));
            let matte = item(&mut s, "item.newColorMatte", json!({"color": {"rgb": "#0000FF"}, "duration": SECOND}));
            s.execute("timeline.place", json!({"item": bars, "track": "V1", "audioTrack": "A1", "time": 0})).unwrap();
            s.execute("sequence.nestSequences", json!({"on": !as_clips})).unwrap();
            // an edit that was tried would be refused for its ids
            let ids = s.project.next_id;
            for (second, ignored) in [(matte, "ignoreVideo"), (empty.0, "ignoreAudio")] {
                let row = json!({"items": [bars, second], "ordering": "selection", "method": method, ignored: true, "overlap": 0});
                if second == empty.0 && !as_clips {
                    continue;
                }
                std::sync::Arc::make_mut(&mut s.project).next_id = kition_film_project::MAX_TOOL_ID + 1;
                let (project, undo) = (s.project.clone(), s.history.undo.len());
                let refused = s.execute("clip.automateToSequence", row).unwrap_err().to_string();
                assert!(refused.contains("no destination track for this"), "{method}: {refused}");
                assert!(std::sync::Arc::ptr_eq(&s.project, &project) && s.history.undo.len() == undo, "nothing is placed");
                std::sync::Arc::make_mut(&mut s.project).next_id = ids;
            }
            // what each of them has a track for goes in
            let row = json!({"items": [bars, matte], "ordering": "selection", "method": method, "overlap": 0});
            assert_eq!(s.execute("clip.automateToSequence", row).unwrap()["placed"], 2, "{method}");
        }
    }
}

/// The track chosen for the source goes with the step that added it: the source goes to the first track of the
/// kind, and a sequence that goes in as its clips keeps its pictures beside its sounds.
#[test]
fn the_track_of_a_source_goes_with_the_step_that_added_it() {
    for method in ["insert", "overwrite"] {
        for (add, kind) in [(json!({"video": 1, "audio": 0}), TrackKind::Video), (json!({"video": 0, "audio": 1}), TrackKind::Audio)] {
            let mut s = Session::default();
            let source = new_sequence(&mut s, 24, 1);
            let bars = s.execute("item.newBarsAndTone", json!({"duration": SECOND})).unwrap()["item"].clone();
            s.execute("timeline.place", json!({"item": bars, "track": "V1", "audioTrack": "A1", "time": 0})).unwrap();
            let target = new_sequence(&mut s, 24, 1);
            s.execute("sequence.nestSequences", json!({"on": false})).unwrap();
            let before = s.targeting();
            s.execute("sequence.addTracks", add).unwrap();
            let new = s.active_sequence().unwrap().tracks(kind).last().unwrap().id;
            s.execute("timeline.setTargeting", json!({"track": new.0, "targeted": true, "sourcePatch": true})).unwrap();
            let chosen = s.targeting();
            assert!([chosen.video_dest, chosen.audio_dest].contains(&Some(new)) && chosen.targeted.contains(&new));
            s.execute("edit.undo", json!({})).unwrap();
            for now in [s.targeting(), s.state.targeting[&target].clone()] {
                assert_eq!((now.video_dest, now.audio_dest), (before.video_dest, before.audio_dest), "{method}");
                assert!(!now.targeted.contains(&new));
            }
            let row = json!({"items": [source.0], "ordering": "selection", "method": method});
            let placed = s.execute("clip.automateToSequence", row).unwrap();
            assert_eq!(placed["clips"].as_array().unwrap().len(), 2, "{method}");
            let on = [TrackKind::Video, TrackKind::Audio].map(|kind| clips(&s, kind, 0).len());
            assert_eq!(on, [1, 1], "{method}: the picture and its sound");

            // a track deleted by itself is no destination either
            s.execute("sequence.addTracks", json!({"video": 1, "audio": 0})).unwrap();
            let new = s.active_sequence().unwrap().video_tracks.last().unwrap().id;
            s.execute("timeline.setTargeting", json!({"track": new.0, "sourcePatch": true})).unwrap();
            s.execute("sequence.deleteTrack", json!({"track": new.0})).unwrap();
            assert_eq!(s.targeting().video_dest, before.video_dest);
        }
    }
}

/// A row, and a single source, whose track is not in the sequence or is one of the other kind are refused with
/// nothing placed, also when what goes on the other track could be.
#[test]
fn a_source_is_refused_whole_when_one_of_its_tracks_is_not_there() {
    let mut s = Session::default();
    let source = new_sequence(&mut s, 24, 1);
    let bars = s.execute("item.newBarsAndTone", json!({"duration": SECOND})).unwrap()["item"].clone();
    s.execute("timeline.place", json!({"item": bars, "track": "V1", "audioTrack": "A1", "time": 0})).unwrap();
    new_sequence(&mut s, 24, 1);
    s.execute("sequence.nestSequences", json!({"on": false})).unwrap();
    let q = s.active_sequence().unwrap();
    let (v1, a1) = (q.video_tracks[0].id, q.audio_tracks[0].id);
    let gone = kition_film_project::TrackId(999_999);
    let range = TimeRange::new(Tick::ZERO, Tick(SECOND));
    let (project, undo) = (s.project.clone(), s.history.undo.len());
    let bars = ItemId(bars.as_u64().unwrap());
    for (vdest, adest, named) in [(gone, a1, "video"), (v1, gone, "audio"), (a1, a1, "video"), (v1, v1, "audio")] {
        let (vdest, adest) = (Some(vdest), Some(adest));
        let plan = crate::project_tools::AutomationPlan { plan: vec![(source, range)], starts: vec![Tick::ZERO], vdest, adest, overlap: Tick::ZERO };
        let refused = crate::project_tools::automation_tracks(&s, &plan, |_| true).unwrap_err().to_string();
        assert!(refused.contains(&format!("is not a {named} track of this sequence")), "{refused}");
        for item in [source, bars] {
            for insert in [true, false] {
                let refused = crate::commands::place_item(&mut s, item, range, Tick::ZERO, vdest, adest, insert, "Place Clip", None);
                assert!(refused.unwrap_err().to_string().contains(&format!("is not a {named} track of this sequence")));
                assert!(std::sync::Arc::ptr_eq(&s.project, &project) && s.history.undo.len() == undo, "nothing is placed");
            }
        }
    }
}

/// A sequence whose further clips would need a track past the most a sequence has is refused, and nothing
/// is placed.
#[test]
fn a_sequence_placed_as_clips_keeps_to_the_most_tracks_a_sequence_has() {
    for (kind, word) in [(TrackKind::Video, "video"), (TrackKind::Audio, "audio")] {
        let mut s = Session::default();
        let source = layered(&mut s, 2);
        new_sequence(&mut s, 24, 1);
        fill(&mut s, kind);
        s.execute("sequence.nestSequences", json!({"on": false})).unwrap();
        let (project, undo) = (s.project.clone(), s.history.undo.len());
        let refused = s.execute("timeline.place", json!({"item": source.0, "track": "V1", "audioTrack": "A1", "time": 0})).unwrap_err().to_string();
        assert!(refused.contains(&format!("at most 999 {word} tracks")), "{refused}");
        assert!(*s.project == *project && s.history.undo.len() == undo, "nothing is placed");
    }
}

/// A row inserted by Automate to Sequence moves the captions that follow sync by its whole length, and splits
/// one across its place. A locked caption track, and one that does not follow sync, stays.
#[test]
fn an_inserted_row_moves_the_captions_with_the_clips() {
    let mut s = Session::default();
    let items = [layered(&mut s, 1), layered(&mut s, 1)];
    new_sequence(&mut s, 24, 1);
    for state in [json!({}), json!({"locked": true}), json!({"syncLock": false})] {
        let track = s.execute("caption.newTrack", json!({})).unwrap()["track"].clone();
        for (start, text) in [(0, "across"), (3 * SECOND, "after")] {
            s.execute("caption.add", json!({"track": track, "time": start, "duration": 2 * SECOND, "text": text})).unwrap();
        }
        let mut set = state;
        set["track"] = track;
        s.execute("caption.setTrack", set).unwrap();
    }
    s.execute("playhead.set", json!({"time": SECOND})).unwrap();
    let row = json!({"items": items.map(|item| item.0), "ordering": "selection", "method": "insert", "overlap": 0});
    let answer = s.execute("clip.automateToSequence", row).unwrap();
    let starts: Vec<i64> = answer["starts"].as_array().unwrap().iter().map(|start| start.as_i64().unwrap()).collect();
    let length = (starts[1] - starts[0]) * 2;
    let cues = |track: usize| {
        let captions = &s.active_sequence().unwrap().caption_tracks[track].captions;
        captions.iter().map(|c| (c.start.0, c.duration.0)).collect::<Vec<_>>()
    };
    assert_eq!(cues(0), [(0, SECOND), (SECOND + length, SECOND), (3 * SECOND + length, 2 * SECOND)]);
    for kept in [1, 2] {
        assert_eq!(cues(kept), [(0, 2 * SECOND), (3 * SECOND, 2 * SECOND)]);
    }
    // the answer names the caption it split, and the one that goes on with the rest of it
    let of = |index: usize| s.active_sequence().unwrap().caption_tracks[0].captions[index].id.0;
    assert_eq!(answer["cut"], json!([{"caption": of(0), "rest": of(1), "start": SECOND, "duration": length}]));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.active_sequence().unwrap().caption_tracks[0].captions.len(), 2, "one step to undo");
}
