use super::*;
use kition_film_project::{Label, Project, SequenceSettings, TrackKind};
use kition_media_time::FrameRate;
use proptest::prelude::*;

const R: FrameRate = FrameRate::FPS_24;

fn f(n: i64) -> Tick {
    R.tick_of(n)
}

struct Fx {
    seq: Sequence,
    next: u64,
}

fn media(_: ItemId) -> Option<Tick> {
    Some(f(1000))
}

impl Fx {
    fn new() -> Self {
        let mut p = Project::new("t");
        let s = p.new_sequence("s", SequenceSettings { frame_rate: R, ..Default::default() }, 3, 2, None);
        let seq = p.sequence(s).unwrap().clone();
        Self { seq, next: 10_000 }
    }
    fn ctx<'a>(next: &'a mut u64) -> EditCtx<'a> {
        EditCtx { next_id: next, media_duration: &media, media_start: &|_| Tick::ZERO, min_duration: f(1) }
    }
    fn v(&self, i: usize) -> TrackId {
        self.seq.video_tracks[i].id
    }
    fn a(&self, i: usize) -> TrackId {
        self.seq.audio_tracks[i].id
    }
    fn item(&mut self, start: i64, dur: i64, src_in: i64) -> TrackItem {
        self.next += 1;
        TrackItem {
            id: ClipId(self.next),
            item: ItemId(1),
            name: format!("c{}", self.next),
            label: Label::Iris,
            start: f(start),
            duration: f(dur),
            source_in: f(src_in),
            speed: 1.0,
            reverse: false,
            enabled: true,
            link: None,
            group: None,
            effects: vec![],
            markers: vec![],
            gain: 0.0,
            frame_hold: None,
            scale_to_frame: false,
            audio_mixing: None,
            multicam: None,
            time_interpolation: Default::default(),
            hold_filters: false,
            field_options: None,
            source_channels: Vec::new(),
            audio_stream: 0,
            graphic: None,
        }
    }
    fn put(&mut self, track: TrackId, start: i64, dur: i64, src_in: i64) -> ClipId {
        let it = self.item(start, dur, src_in);
        let id = it.id;
        let mut n = self.next;
        overwrite(&mut self.seq, vec![(track, it)], &mut Self::ctx(&mut n)).unwrap();
        self.next = n;
        id
    }
    fn spans(&self, track: TrackId) -> Vec<(i64, i64)> {
        self.seq.track(track).unwrap().items.iter().map(|i| (R.frame_at(i.start), R.frame_at(i.duration))).collect()
    }
}

#[test]
fn overwrite_splits_underlying() {
    let mut fx = Fx::new();
    let v1 = fx.v(0);
    fx.put(v1, 0, 100, 0);
    fx.put(v1, 40, 20, 500);
    assert_eq!(fx.spans(v1), vec![(0, 40), (40, 20), (60, 40)]);
    let right = &fx.seq.track(v1).unwrap().items[2];
    assert_eq!(right.source_in, f(60), "right remainder keeps media continuity");
    fx.seq.check().unwrap();
}

#[test]
fn insert_ripples_sync_locked_tracks() {
    let mut fx = Fx::new();
    let (v1, v2, a1) = (fx.v(0), fx.v(1), fx.a(0));
    fx.put(v1, 0, 50, 0);
    fx.put(v2, 60, 10, 0);
    fx.put(a1, 0, 100, 0);
    fx.seq.track_mut(v2).unwrap().sync_lock = false;
    let it = fx.item(20, 10, 0);
    let mut n = fx.next;
    insert(&mut fx.seq, vec![(v1, it)], &mut Fx::ctx(&mut n)).unwrap();
    fx.next = n;
    assert_eq!(fx.spans(v1), vec![(0, 20), (20, 10), (30, 30)]);
    assert_eq!(fx.spans(a1), vec![(0, 20), (30, 80)], "sync-locked audio split and shifted");
    assert_eq!(fx.spans(v2), vec![(60, 10)], "not sync-locked: untouched");
}

fn insert_at_dissolve(at: i64, start: i64, align: kition_film_project::TransitionAlign) -> Fx {
    let mut fx = Fx::new();
    let v = fx.v(0);
    for (track, effect) in [(v, "crossDissolve"), (fx.a(0), "constantPower")] {
        let a = fx.put(track, 0, 10, 10);
        let b = fx.put(track, 10, 10, 10);
        let c = fx.put(track, 20, 10, 10);
        let cross = |id, start, from, to, align| Transition {
            id: TransitionId(id),
            effect: kition_film_project::find_effect(effect).unwrap().instance(),
            start: f(start),
            duration: f(4),
            from: Some(from),
            to: Some(to),
            align,
            reverse: false,
        };
        let first = if track == v { 1 } else { 3 };
        fx.seq.track_mut(track).unwrap().transitions = vec![cross(first, start, a, b, align), cross(first + 1, 18, b, c, Default::default())];
    }
    let it = fx.item(at, 5, 0);
    fx.next += 1; // The split pieces need fresh ids after the placed clip.
    insert(&mut fx.seq, vec![(v, it)], &mut Fx::ctx(&mut fx.next)).unwrap();
    fx.seq.check().unwrap();
    fx
}

#[test]
fn insert_transition_separates_the_clips_at_the_cut() {
    use kition_film_project::TransitionAlign::{CenterAtCut, EndAtCut, StartAtCut};
    for (start, align) in [(8, CenterAtCut), (10, StartAtCut), (6, EndAtCut)] {
        let fx = insert_at_dissolve(10, start, align);
        assert_eq!(fx.spans(fx.v(0)), [(0, 10), (10, 5), (15, 10), (25, 10)]);
        assert_eq!(fx.spans(fx.a(0)), [(0, 10), (15, 10), (25, 10)]);
        for tid in [fx.v(0), fx.a(0)] {
            let tr = &fx.seq.track(tid).unwrap().transitions;
            assert_eq!(tr.len(), 1, "transition still joins separated clips at {align:?}");
            assert_eq!(tr[0].start, f(23), "the later crossfade follows its cut");
        }
    }
}

#[test]
fn insert_transition_keeps_the_new_frames_clear() {
    for at in [9, 11, 8, 12] {
        let fx = insert_at_dissolve(at, 8, Default::default());
        for tid in [fx.v(0), fx.a(0)] {
            let track = fx.seq.track(tid).unwrap();
            let gap = TimeRange::new(f(at), f(5));
            assert!(!track.transitions.iter().any(|tr| tr.range().overlaps(&gap)), "old transition covers inserted frames at {at}");
            // Touching only the outside edge of the dissolve keeps it on the original cut.
            if at == 8 || at == 12 {
                let tr = &track.transitions[0];
                let cut = if at == 8 { f(15) } else { f(10) };
                assert_eq!(tr.start + f(2), cut);
                assert_eq!(track.item(tr.from.unwrap()).unwrap().end(), cut);
                assert_eq!(track.item(tr.to.unwrap()).unwrap().start, cut);
            }
        }
    }
}

#[test]
fn razor_keeps_content_continuous() {
    let mut fx = Fx::new();
    let v1 = fx.v(0);
    let c = fx.put(v1, 10, 100, 200);
    let before = fx.seq.find_item(c).unwrap().1.source_time_at(f(70));
    let mut n = fx.next;
    let new = razor(&mut fx.seq, &[], f(50), &mut Fx::ctx(&mut n));
    assert_eq!(new.len(), 1);
    let right = fx.seq.find_item(new[0]).unwrap().1;
    assert_eq!(right.source_time_at(f(70)), before);
    assert_eq!(fx.spans(v1), vec![(10, 40), (50, 60)]);
}

// A 150% clip holds the picture halfway through a scale animation.
fn held_picture(reverse: bool, hold_filters: bool) -> (Fx, TrackItem) {
    use kition_film_project::{ParamValue, find_effect};

    let mut fx = Fx::new();
    let mut clip = fx.item(10, 80, 4);
    // Fx::item assigns the current counter. EditCtx::alloc needs the next free ID.
    fx.next += 1;
    clip.speed = 1.5;
    clip.reverse = reverse;
    clip.frame_hold = Some(f(64));
    clip.hold_filters = hold_filters;
    let mut motion = find_effect("motion").unwrap().instance();
    let scale = motion.param_mut("scale").unwrap();
    scale.put_keyframe(f(4), ParamValue::Float(1.0));
    scale.put_keyframe(f(124), ParamValue::Float(2.0));
    clip.effects.push(motion);
    fx.seq.video_tracks[0].items.push(clip.clone());
    (fx, clip)
}

fn check_held_picture(before: &TrackItem, after: &TrackItem, shift: Tick, edit: &str) {
    let scale = |clip: &TrackItem, t| clip.effect("motion").unwrap().f64_at("scale", clip.effect_time_at(t));
    for t in [f(30), f(47), f(89)] {
        assert_eq!(after.source_time_at(t + shift), f(64));
        assert_eq!(scale(after, t + shift), scale(before, t), "{edit} shifted Motion on a held clip");
        if before.hold_filters {
            assert_eq!(scale(after, t + shift), 1.5);
        }
    }
}

#[test]
fn held_motion_survives_a_razor_cut() {
    for reverse in [false, true] {
        for hold in [false, true] {
            let (mut fx, before) = held_picture(reverse, hold);
            let ids = razor(&mut fx.seq, &[], f(30), &mut Fx::ctx(&mut fx.next));
            assert_eq!(ids.len(), 1);
            assert_ne!(ids[0], before.id);
            let right = fx.seq.find_item(ids[0]).unwrap().1;
            assert_eq!(right.start, f(30));
            check_held_picture(&before, right, Tick::ZERO, "razor");
        }
    }
}

#[test]
fn held_motion_survives_regular_and_ripple_trims() {
    for mode in [TrimMode::Regular, TrimMode::Ripple] {
        for reverse in [false, true] {
            for hold in [false, true] {
                let (mut fx, before) = held_picture(reverse, hold);
                let d = trim(&mut fx.seq, before.id, Edge::In, mode, f(20), &mut Fx::ctx(&mut fx.next)).unwrap();
                assert_eq!(d, f(20));
                let shift = if mode == TrimMode::Ripple { -d } else { Tick::ZERO };
                check_held_picture(&before, fx.seq.find_item(before.id).unwrap().1, shift, "trim");
            }
        }
    }
}

#[test]
fn held_motion_follows_a_linked_ripple_trim() {
    let (mut fx, before) = held_picture(false, false);
    let sound = fx.put(fx.a(0), 10, 80, 4);
    for id in [before.id, sound] {
        fx.seq.find_item_mut(id).unwrap().1.link = Some(7);
    }
    let d = ripple_trim_group(&mut fx.seq, &[before.id, sound], Edge::In, f(20), &mut Fx::ctx(&mut fx.next)).unwrap();
    assert_eq!(fx.seq.find_item(sound).unwrap().1.source_in, f(24));
    check_held_picture(&before, fx.seq.find_item(before.id).unwrap().1, -d, "linked ripple");
}

#[test]
fn held_motion_can_extend_past_the_media_start() {
    let (mut fx, before) = held_picture(false, false);
    let d = trim(&mut fx.seq, before.id, Edge::In, TrimMode::Regular, -f(8), &mut Fx::ctx(&mut fx.next)).unwrap();
    assert_eq!(d, -f(8));
    fx.seq.check().unwrap();
    let after = fx.seq.find_item(before.id).unwrap().1;
    assert_eq!(after.source_time_at(f(2)), f(64));
    check_held_picture(&before, after, Tick::ZERO, "extension");

    // The moving clock now starts before zero. This must not force a later edit to move.
    let prev = fx.put(fx.v(0), 0, 2, 0);
    let ctx = Fx::ctx(&mut fx.next);
    assert_eq!(clamp_slip(&fx.seq, before.id, Tick::ZERO, &ctx).unwrap(), Tick::ZERO);
    assert_eq!(clamp_roll(&fx.seq, prev, before.id, Tick::ZERO, &ctx).unwrap(), Tick::ZERO);
}

#[test]
fn extract_and_lift() {
    let mut fx = Fx::new();
    let (v1, a1) = (fx.v(0), fx.a(0));
    fx.put(v1, 0, 100, 0);
    fx.put(a1, 0, 100, 0);
    let mut n = fx.next;
    lift(&mut fx.seq, &[v1], TimeRange::new(f(10), f(10)), &mut Fx::ctx(&mut n));
    assert_eq!(fx.spans(v1), vec![(0, 10), (20, 80)]);
    extract(&mut fx.seq, &[v1], TimeRange::new(f(30), f(10)), &mut Fx::ctx(&mut n));
    assert_eq!(fx.spans(v1), vec![(0, 10), (20, 10), (30, 60)]);
    assert_eq!(fx.spans(a1), vec![(0, 30), (30, 60)]);
}

fn add_cue(fx: &mut Fx, start: i64, duration: i64, text: &str) -> ClipId {
    use kition_film_project::{CaptionFormat, CaptionTrack};

    let track = TrackId(900);
    fx.seq.caption_tracks.push(CaptionTrack::new(track, "Subtitle".into(), CaptionFormat::Subtitle));
    let mut n = 20_000;
    captions::add_caption(&mut fx.seq, track, f(start), f(duration), text, &mut Fx::ctx(&mut n)).unwrap()
}

#[test]
fn ripple_caption_insert_delete_round_trip() {
    let mut fx = Fx::new();
    let v = fx.v(0);
    fx.put(v, 0, 48, 0);
    let cue = add_cue(&mut fx, 5, 19, "SEA <00:00:00.500>foam");
    let before = fx.seq.caption_tracks.clone();
    let lead = fx.item(0, 24, 0);
    let mut n = fx.next;
    let ids = insert(&mut fx.seq, vec![(v, lead)], &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(fx.seq.find_caption(cue).unwrap().1.start, f(29));
    assert_eq!(fx.spans(v), vec![(0, 24), (24, 48)]);

    ripple_delete_items(&mut fx.seq, &ids).unwrap();
    assert_eq!(fx.spans(v), vec![(0, 48)]);
    assert_eq!(fx.seq.find_caption(cue).unwrap().1.start, f(5), "caption stayed behind after ripple delete");
    assert_eq!(fx.seq.caption_tracks, before, "restore the word timestamp too");
}

#[test]
fn ripple_caption_trim_and_gap_follow_only_sync_locked_tracks() {
    for (locked, sync_lock) in [(false, true), (true, true), (false, false)] {
        let mut fx = Fx::new();
        let v = fx.v(0);
        let lead = fx.put(v, 0, 24, 0);
        fx.put(v, 24, 48, 0);
        let cue = add_cue(&mut fx, 29, 19, "SEA");
        fx.seq.caption_tracks[0].locked = locked;
        fx.seq.caption_tracks[0].sync_lock = sync_lock;
        let check = |fx: &Fx, start| {
            let want = if !locked && sync_lock { start + 5 } else { 29 };
            assert_eq!(fx.spans(v).last(), Some(&(start, 48)));
            assert_eq!(fx.seq.find_caption(cue).unwrap().1.start, f(want));
        };
        let mut n = fx.next;
        ripple_trim_group(&mut fx.seq, &[lead], Edge::Out, -f(14), &mut Fx::ctx(&mut n)).unwrap();
        check(&fx, 10);
        ripple_trim_group(&mut fx.seq, &[lead], Edge::Out, f(2), &mut Fx::ctx(&mut n)).unwrap();
        check(&fx, 12);
        trim(&mut fx.seq, lead, Edge::In, TrimMode::Ripple, f(4), &mut Fx::ctx(&mut n)).unwrap();
        check(&fx, 8);
        delete_items(&mut fx.seq, &[lead]);
        check(&fx, 8);
        close_gap(&mut fx.seq, v, f(3)).unwrap();
        check(&fx, 0);
        fx.seq.check().unwrap();
    }
}

#[test]
fn ripple_caption_conflict_leaves_the_whole_edit_untouched() {
    let mut fx = Fx::new();
    let v = fx.v(0);
    let first = fx.put(v, 0, 24, 0);
    let last = fx.put(v, 48, 24, 0);
    add_cue(&mut fx, 12, 24, "crossing");
    let before = fx.seq.clone();
    assert_eq!(ripple_delete_items(&mut fx.seq, &[first, last]), Err(EditError::SyncLockConflict("C1".into())));
    assert_eq!(fx.seq, before);
}

#[test]
fn ripple_delete_and_conflict() {
    let mut fx = Fx::new();
    let (v1, a1) = (fx.v(0), fx.a(0));
    let a = fx.put(v1, 0, 10, 0);
    fx.put(v1, 10, 10, 0);
    ripple_delete_items(&mut fx.seq, &[a]).unwrap();
    assert_eq!(fx.spans(v1), vec![(0, 10)]);
    // audio under the gap blocks the ripple
    let b = fx.put(v1, 20, 10, 0);
    fx.put(a1, 22, 3, 0);
    assert_eq!(ripple_delete_items(&mut fx.seq, &[b]), Err(EditError::SyncLockConflict("A1".into())), "names the track in the way");
    assert_eq!(fx.spans(v1), vec![(0, 10), (20, 10)], "unchanged on failure");
}

#[test]
fn ripple_delete_closes_the_time_free_on_every_track() {
    // four clips on V1 with their sounds on A1; the second sound starts 2 early and ends 2 late
    let build = || {
        let mut fx = Fx::new();
        let (v1, a1) = (fx.v(0), fx.a(0));
        let v: Vec<ClipId> = [(0, 10), (10, 10), (20, 10), (30, 10)].iter().map(|(s, d)| fx.put(v1, *s, *d, 0)).collect();
        let a: Vec<ClipId> = [(0, 8), (8, 14), (22, 8), (30, 10)].iter().map(|(s, d)| fx.put(a1, *s, *d, 0)).collect();
        (fx, v, a)
    };
    let span = |start, len| TimeRange::new(f(start), f(len));
    // one clip with a split edit on both sides: the picture's stretch closes, everything later stays in sync
    let (mut fx, v, a) = build();
    assert_eq!(ripple_delete_items(&mut fx.seq, &[v[1], a[1]]), Ok(vec![span(10, 10)]));
    assert_eq!(fx.spans(fx.v(0)), vec![(0, 10), (10, 10), (20, 10)]);
    assert_eq!(fx.spans(fx.a(0)), vec![(0, 8), (12, 8), (20, 10)]);
    fx.seq.check().unwrap();
    // two neighbours with a split edit between them close as one stretch
    let (mut fx, v, a) = build();
    assert_eq!(ripple_delete_items(&mut fx.seq, &[v[1], a[1], v[2], a[2]]), Ok(vec![span(10, 20)]));
    assert_eq!(fx.spans(fx.v(0)), vec![(0, 10), (10, 10)]);
    assert_eq!(fx.spans(fx.a(0)), vec![(0, 8), (10, 10)]);
    // clips apart in time each close their own gap
    let (mut fx, v, a) = build();
    assert_eq!(ripple_delete_items(&mut fx.seq, &[v[0], a[0], v[3], a[3]]), Ok(vec![span(0, 8), span(30, 10)]));
    fx.seq.check().unwrap();

    // straight cuts with the sounds on alternating tracks: V1 [0,10) [10,20) [20,30), A1 [0,10) [20,30), A2 [10,20)
    let mut fx = Fx::new();
    let (v1, a1, a2) = (fx.v(0), fx.a(0), fx.a(1));
    let v: Vec<ClipId> = [0, 10, 20].iter().map(|s| fx.put(v1, *s, 10, 0)).collect();
    let (s0, s1) = (fx.put(a1, 0, 10, 0), fx.put(a2, 10, 10, 0));
    fx.put(a1, 20, 10, 0);
    assert_eq!(ripple_delete_items(&mut fx.seq, &[v[0], s0, v[1], s1]), Ok(vec![span(0, 20)]));
    assert_eq!((fx.spans(v1), fx.spans(a1), fx.spans(a2)), (vec![(0, 10)], vec![(0, 10)], vec![]));

    // a sound shorter than its picture with nothing round it: the whole picture closes
    let mut fx = Fx::new();
    let (v1, a1) = (fx.v(0), fx.a(0));
    let (p, s) = (fx.put(v1, 10, 10, 0), fx.put(a1, 12, 6, 0));
    fx.put(v1, 20, 10, 0);
    fx.put(a1, 20, 10, 0);
    assert_eq!(ripple_delete_items(&mut fx.seq, &[p, s]), Ok(vec![span(10, 10)]));
    // with the neighbours' sound right up against it, only the sound's stretch can close
    let mut fx = Fx::new();
    let (v1, a1) = (fx.v(0), fx.a(0));
    fx.put(a1, 0, 12, 0);
    let (p, s) = (fx.put(v1, 10, 10, 0), fx.put(a1, 12, 6, 0));
    fx.put(v1, 20, 10, 0);
    fx.put(a1, 18, 12, 0);
    assert_eq!(ripple_delete_items(&mut fx.seq, &[p, s]), Ok(vec![span(12, 6)]));
    assert_eq!((fx.spans(v1), fx.spans(a1)), (vec![(14, 10)], vec![(0, 12), (12, 12)]));

    // a linked sound on a locked track stays, and does not shrink the gap that closes
    let mut fx = Fx::new();
    let (v1, a1) = (fx.v(0), fx.a(0));
    let (p, s) = (fx.put(v1, 10, 10, 0), fx.put(a1, 12, 6, 0));
    fx.put(v1, 20, 10, 0);
    fx.seq.track_mut(a1).unwrap().locked = true;
    fx.seq.track_mut(a1).unwrap().sync_lock = false;
    assert_eq!(ripple_delete_items(&mut fx.seq, &[p, s]), Ok(vec![span(10, 10)]));
    assert_eq!((fx.spans(v1), fx.spans(a1)), (vec![(10, 10)], vec![(12, 6)]));

    // nothing can close: what stays on each track covers the other track's deleted time. Refused, unchanged.
    let mut fx = Fx::new();
    let (v1, a1) = (fx.v(0), fx.a(0));
    let x = fx.put(v1, 10, 10, 0);
    fx.put(v1, 30, 10, 0);
    fx.put(a1, 10, 10, 0);
    let y = fx.put(a1, 30, 10, 0);
    let before = fx.seq.clone();
    assert!(matches!(ripple_delete_items(&mut fx.seq, &[x, y]), Err(EditError::Other(_))));
    assert_eq!(fx.seq, before);
}

#[test]
fn close_gap_works() {
    let mut fx = Fx::new();
    let v1 = fx.v(0);
    fx.put(v1, 0, 10, 0);
    fx.put(v1, 25, 10, 0);
    close_gap(&mut fx.seq, v1, f(15)).unwrap();
    assert_eq!(fx.spans(v1), vec![(0, 10), (10, 10)]);
}

#[test]
fn regular_trim_respects_neighbours_and_handles() {
    let mut fx = Fx::new();
    let v1 = fx.v(0);
    let a = fx.put(v1, 0, 10, 5);
    fx.put(v1, 12, 10, 0);
    let mut n = fx.next;
    // out: only 2 frames of space before the neighbour
    let d = trim(&mut fx.seq, a, Edge::Out, TrimMode::Regular, f(5), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(d, f(2));
    // in: 5 frames of head handle, but item starts at 0 so no space to the left
    let d = trim(&mut fx.seq, a, Edge::In, TrimMode::Regular, -f(3), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(d, Tick::ZERO);
    let d = trim(&mut fx.seq, a, Edge::In, TrimMode::Regular, f(3), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(d, f(3));
    assert_eq!(fx.seq.find_item(a).unwrap().1.source_in, f(8));
    fx.seq.check().unwrap();
}

#[test]
fn ripple_trim_shifts_following() {
    let mut fx = Fx::new();
    let (v1, a1) = (fx.v(0), fx.a(0));
    let a = fx.put(v1, 0, 10, 0);
    fx.put(v1, 10, 10, 0);
    fx.put(a1, 30, 5, 0);
    let mut n = fx.next;
    trim(&mut fx.seq, a, Edge::Out, TrimMode::Ripple, f(4), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(fx.spans(v1), vec![(0, 14), (14, 10)]);
    assert_eq!(fx.spans(a1), vec![(34, 5)]);
    trim(&mut fx.seq, a, Edge::In, TrimMode::Ripple, f(2), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(fx.spans(v1), vec![(0, 12), (12, 10)]);
}

#[test]
fn ripple_trim_group_takes_a_split_edit_along() {
    // V1: a [0,10) then b [10,20). b's linked sound leads it by 4 on sync-locked A1: [6,20).
    let mut fx = Fx::new();
    let (v1, a1) = (fx.v(0), fx.a(0));
    let a = fx.put(v1, 0, 10, 0);
    let b = fx.put(v1, 10, 10, 0);
    let sound = fx.put(a1, 6, 14, 0);
    for c in [b, sound] {
        fx.seq.find_item_mut(c).unwrap().1.link = Some(7);
    }
    let mut n = fx.next;
    ripple_trim_group(&mut fx.seq, &[a], Edge::Out, f(3), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!((fx.spans(v1), fx.spans(a1)), (vec![(0, 13), (13, 10)], vec![(9, 14)]), "longer: the early sound follows its picture");
    ripple_trim_group(&mut fx.seq, &[a], Edge::Out, -f(5), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!((fx.spans(v1), fx.spans(a1)), (vec![(0, 8), (8, 10)], vec![(4, 14)]), "shorter: it follows too");
    // the sound would start before the sequence does: refused, nothing changes
    assert!(matches!(ripple_trim_group(&mut fx.seq, &[a], Edge::Out, -f(5), &mut Fx::ctx(&mut n)), Err(EditError::SyncLockConflict(_))));
    // another clip right before the sound leaves it no room either
    fx.put(a1, 0, 4, 0);
    assert!(matches!(ripple_trim_group(&mut fx.seq, &[a], Edge::Out, -f(2), &mut Fx::ctx(&mut n)), Err(EditError::SyncLockConflict(_))));
    assert_eq!((fx.spans(v1), fx.spans(a1)), (vec![(0, 8), (8, 10)], vec![(0, 4), (4, 14)]), "unchanged on failure");
    // a linked clip that ends before the cut is not a split edit and stays where it is
    let early = fx.put(fx.a(1), 0, 3, 0);
    fx.seq.find_item_mut(early).unwrap().1.link = Some(7);
    ripple_trim_group(&mut fx.seq, &[a], Edge::Out, f(2), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(fx.spans(fx.a(1)), vec![(0, 3)]);
    fx.seq.check().unwrap();

    // In edge: V1 b [10,20), c [20,30); c's sound starts 12 early on A1: [8,30). b loses 3 at its head.
    let mut fx = Fx::new();
    let (v1, v2, a1, a2) = (fx.v(0), fx.v(1), fx.a(0), fx.a(1));
    fx.put(v1, 0, 10, 0);
    let b = fx.put(v1, 10, 10, 0);
    let c = fx.put(v1, 20, 10, 0);
    let c_sound = fx.put(a1, 8, 22, 0);
    // two more clips linked to b that the caller did not put in the group
    let b_sound = fx.put(a2, 10, 10, 0);
    let b_top = fx.put(v2, 12, 8, 0);
    for (x, link) in [(c, 7), (c_sound, 7), (b, 8), (b_sound, 8), (b_top, 8)] {
        fx.seq.find_item_mut(x).unwrap().1.link = Some(link);
    }
    let mut n = fx.next;
    ripple_trim_group(&mut fx.seq, &[b], Edge::In, f(3), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!((fx.spans(v1), fx.spans(a1)), (vec![(0, 10), (10, 7), (17, 10)], vec![(5, 22)]), "c and its early sound move up together");
    assert_eq!((fx.spans(v2), fx.spans(a2)), (vec![(9, 8)], vec![(10, 10)]), "the trimmed clip's own partners never follow");

    // a crossfade into the early sound from a clip that stays behind no longer sits on a cut: it goes
    let mut fx = Fx::new();
    let (v1, a1) = (fx.v(0), fx.a(0));
    let a = fx.put(v1, 0, 10, 0);
    let b = fx.put(v1, 10, 10, 0);
    let stays = fx.put(a1, 0, 6, 0);
    let sound = fx.put(a1, 6, 14, 0);
    for x in [b, sound] {
        fx.seq.find_item_mut(x).unwrap().1.link = Some(7);
    }
    fx.seq.track_mut(a1).unwrap().transitions = vec![Transition {
        id: TransitionId(1),
        effect: kition_film_project::find_effect("crossDissolve").unwrap().instance(),
        start: f(4),
        duration: f(4),
        from: Some(stays),
        to: Some(sound),
        align: Default::default(),
        reverse: false,
    }];
    let mut n = fx.next;
    ripple_trim_group(&mut fx.seq, &[a], Edge::Out, f(3), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(fx.spans(a1), vec![(0, 6), (9, 14)]);
    assert!(fx.seq.track(a1).unwrap().transitions.is_empty());
}

fn restricted(next: &mut u64) -> EditCtx<'_> {
    EditCtx { next_id: next, media_duration: &|_| Some(f(100)), media_start: &|_| f(10), min_duration: f(1) }
}

#[test]
fn reversed_handles_use_the_opposite_media_ends() {
    // [16, 88) at double speed leaves six timeline frames at the In and three at the Out.
    for mode in [TrimMode::Regular, TrimMode::Ripple] {
        for (edge, request, limit, bounds) in [(Edge::In, -9, -6, (16, 100)), (Edge::Out, 9, 3, (10, 88))] {
            let mut fx = Fx::new();
            let id = fx.put(fx.v(0), 20, 36, 16);
            let clip = fx.seq.find_item_mut(id).unwrap().1;
            clip.speed = 2.0;
            clip.reverse = true;
            let mut ctx = restricted(&mut fx.next);
            let preview = clamp_trim(&fx.seq, id, edge, mode, f(request), &ctx).unwrap();
            assert_eq!(preview, f(limit), "reverse trim used the wrong handle");
            assert_eq!(trim(&mut fx.seq, id, edge, mode, f(request), &mut ctx).unwrap(), preview);
            let after = fx.seq.find_item(id).unwrap().1;
            assert_eq!((after.source_in, after.source_out()), (f(bounds.0), f(bounds.1)));
        }
    }
}

#[test]
fn reversed_handles_limit_a_linked_ripple() {
    let mut fx = Fx::new();
    let video = fx.put(fx.v(0), 0, 40, 12);
    let audio = fx.put(fx.a(0), 0, 40, 10);
    for id in [video, audio] {
        fx.seq.find_item_mut(id).unwrap().1.link = Some(7);
    }
    fx.seq.find_item_mut(video).unwrap().1.reverse = true;
    let d = ripple_trim_group(&mut fx.seq, &[audio, video], Edge::Out, f(8), &mut restricted(&mut fx.next)).unwrap();
    assert_eq!(d, f(2), "linked ripple crossed the subclip In");
    assert_eq!(fx.seq.find_item(video).unwrap().1.source_in, f(10));
    assert_eq!(fx.seq.find_item(audio).unwrap().1.duration, f(42));
    fx.seq.check().unwrap();
}

fn check_reversed_neighbours(sliding: bool) {
    for (request, limit) in [(8, 2), (-12, -10)] {
        let mut fx = Fx::new();
        let track = fx.v(0);
        let left = fx.put(track, 0, 40, 12);
        let middle = sliding.then(|| fx.put(track, 40, 10, 20));
        let right = fx.put(track, if sliding { 50 } else { 40 }, 40, 50);
        for id in [left, right] {
            fx.seq.find_item_mut(id).unwrap().1.reverse = true;
        }
        let before = fx.seq.clone();
        let mut ctx = restricted(&mut fx.next);
        let d = if let Some(clip) = middle {
            slide(&mut fx.seq, clip, f(request), &mut ctx).unwrap()
        } else {
            roll(&mut fx.seq, left, right, f(request), &mut ctx).unwrap()
        };
        assert_eq!(d, f(limit), "wrong reversed neighbour limit for sliding={sliding}");
        for (id, t) in [(left, f(20)), (right, f(70))] {
            let source = |seq: &Sequence| seq.find_item(id).unwrap().1.source_time_at(t);
            assert_eq!(source(&fx.seq), source(&before));
        }
        fx.seq.check().unwrap();
    }
}

#[test]
fn reversed_handles_keep_roll_media_in_place() {
    check_reversed_neighbours(false);
}

#[test]
fn reversed_handles_keep_slide_media_in_place() {
    check_reversed_neighbours(true);
}

#[test]
fn roll_slip_slide() {
    let mut fx = Fx::new();
    let v1 = fx.v(0);
    let a = fx.put(v1, 0, 10, 10);
    let b = fx.put(v1, 10, 10, 10);
    let c = fx.put(v1, 20, 10, 10);
    let mut n = fx.next;
    roll(&mut fx.seq, a, b, f(3), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(fx.spans(v1), vec![(0, 13), (13, 7), (20, 10)]);
    assert_eq!(fx.seq.find_item(b).unwrap().1.source_in, f(13));
    let d = slip(&mut fx.seq, c, -f(50), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(d, -f(10), "slip clamps at media start");
    slide(&mut fx.seq, b, f(2), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(fx.spans(v1), vec![(0, 15), (15, 7), (22, 8)]);
    fx.seq.check().unwrap();
}

#[test]
fn transitions_stay_on_their_cuts() {
    let mut fx = Fx::new();
    let v1 = fx.v(0);
    let a = fx.put(v1, 0, 10, 10);
    let b = fx.put(v1, 10, 10, 10);
    let c = fx.put(v1, 20, 10, 10);
    let cross = |id, start, from, to| Transition {
        id: TransitionId(id),
        effect: kition_film_project::find_effect("crossDissolve").unwrap().instance(),
        start: f(start),
        duration: f(4),
        from,
        to,
        align: Default::default(),
        reverse: false,
    };
    let t = fx.seq.track_mut(v1).unwrap();
    t.transitions = vec![cross(1, 8, Some(a), Some(b)), cross(2, 18, Some(b), Some(c)), cross(3, 26, Some(c), None)];
    // every transition is centred on its cut (or ends with the clip it fades out)
    let check = |fx: &Fx, what: &str| {
        let t = fx.seq.track(v1).unwrap();
        for tr in &t.transitions {
            let cut = match tr.to {
                Some(to) => t.item(to).unwrap().start,
                None => t.item(tr.from.unwrap()).unwrap().end() - f(2),
            };
            assert_eq!(tr.start + f(2), cut, "{what}: transition {:?} left its cut", tr.id);
        }
        assert_eq!(t.transitions.len(), 3, "{what}");
    };
    let mut n = fx.next;
    trim(&mut fx.seq, a, Edge::Out, TrimMode::Ripple, f(4), &mut Fx::ctx(&mut n)).unwrap();
    check(&fx, "ripple trim out");
    trim(&mut fx.seq, b, Edge::In, TrimMode::Ripple, f(3), &mut Fx::ctx(&mut n)).unwrap();
    check(&fx, "ripple trim in");
    ripple_trim_group(&mut fx.seq, &[b], Edge::Out, -f(2), &mut Fx::ctx(&mut n)).unwrap();
    check(&fx, "ripple trim group");
    roll(&mut fx.seq, b, c, f(2), &mut Fx::ctx(&mut n)).unwrap();
    check(&fx, "roll");
    slide(&mut fx.seq, b, -f(3), &mut Fx::ctx(&mut n)).unwrap();
    check(&fx, "slide");
    set_speed(&mut fx.seq, b, 0.5, false, true, &mut Fx::ctx(&mut n)).unwrap();
    check(&fx, "ripple speed change");
    fx.seq.check().unwrap();
}

// The camera spans [10, 90). The selected angle shows [30, 54), cutting 20 frames
// off the front and 36 off the back. The cut that moves the media In depends on direction.
fn flatten_camera(reverse: bool, hold_filters: Option<bool>) -> (TrackItem, TrackItem, TrackItem) {
    use kition_film_project::{ParamValue, find_effect};

    let mut fx = Fx::new();
    let mut outer = fx.item(200, 24, 30);
    outer.multicam = Some(multicam::default_sel(0));
    let mut camera = fx.item(10, 80, 100);
    camera.speed = 1.5;
    camera.reverse = reverse;
    if let Some(hold) = hold_filters {
        camera.frame_hold = Some(f(160));
        camera.hold_filters = hold;
    }
    let mut motion = find_effect("motion").unwrap().instance();
    let scale = motion.param_mut("scale").unwrap();
    scale.put_keyframe(f(100), ParamValue::Float(1.0));
    scale.put_keyframe(f(220), ParamValue::Float(2.0));
    camera.effects.push(motion);
    let track = &mut fx.seq.video_tracks[0];
    track.items.push(camera.clone());
    let mut pieces = multicam::flatten_items(&outer, track, &mut Fx::ctx(&mut fx.next), &mut HashMap::new()).unwrap();
    assert_eq!(pieces.len(), 1);
    let piece = pieces.pop().unwrap();
    assert_eq!(piece.range(), outer.range());
    (outer, camera, piece)
}

#[test]
fn flatten_camera_sound_keeps_silence_and_gain() {
    let mut fx = Fx::new();
    let mut outer = fx.item(24, 24, 12);
    outer.multicam = Some(multicam::default_sel(0));
    outer.gain = 2.0;
    let mut inner = fx.item(0, 48, 0);
    inner.gain = -3.0;
    let track = &mut fx.seq.audio_tracks[0];
    track.items.push(inner);
    for (enabled, muted, volume, heard) in
        [(true, false, -6.0, true), (false, false, -6.0, false), (true, true, -6.0, false), (true, false, -96.0, false)]
    {
        (track.enabled, track.muted, track.volume) = (enabled, muted, volume);
        let pieces = multicam::flatten_items(&outer, track, &mut Fx::ctx(&mut fx.next), &mut HashMap::new()).unwrap();
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].enabled, heard);
        if heard {
            assert_eq!(pieces[0].gain, -7.0);
        }
        assert_eq!(track.items[0].gain, -3.0);
    }
    track.volume = 6.0;
    track.items[0].gain = -96.0;
    let pieces = multicam::flatten_items(&outer, track, &mut Fx::ctx(&mut fx.next), &mut HashMap::new()).unwrap();
    assert_eq!(pieces[0].gain, -96.0);
    track.items[0].gain = 90.0;
    assert!(multicam::flatten_items(&outer, track, &mut Fx::ctx(&mut fx.next), &mut HashMap::new()).is_err());
    track.items[0].gain = -95.0;
    track.volume = -4.0;
    assert!(multicam::flatten_items(&outer, track, &mut Fx::ctx(&mut fx.next), &mut HashMap::new()).is_err());
}

#[test]
fn flatten_camera_sound_refuses_active_mixer_automation() {
    use kition_film_project::ParamValue;

    for lane in ["volume", "mute"] {
        let mut fx = Fx::new();
        let outer = fx.item(0, 24, 0);
        let inner = fx.item(0, 24, 0);
        let track = &mut fx.seq.audio_tracks[0];
        track.items.push(inner);
        let p = track.lane_mut(lane).unwrap();
        p.put_keyframe(f(0), ParamValue::Float(0.0));
        p.put_keyframe(f(12), ParamValue::Float(1.0));
        assert!(multicam::flatten_items(&outer, track, &mut Fx::ctx(&mut fx.next), &mut HashMap::new()).is_err());
        track.mixer.mode = kition_film_project::AutomationMode::Off;
        track.volume = -3.0;
        let pieces = multicam::flatten_items(&outer, track, &mut Fx::ctx(&mut fx.next), &mut HashMap::new()).unwrap();
        assert_eq!(pieces[0].gain, -3.0);
        assert!(pieces[0].enabled);
    }
}

#[test]
fn flatten_retimed_camera_keeps_the_visible_frames() {
    for reverse in [false, true] {
        let (outer, camera, piece) = flatten_camera(reverse, None);
        for t in [f(200), f(212), f(223)] {
            let nested = outer.source_time_at(t);
            assert_eq!(piece.source_time_at(t), camera.source_time_at(nested), "flatten changed the visible camera frame");
            assert_eq!(piece.effect_time_at(t), camera.effect_time_at(nested));
        }
    }
}

#[test]
fn flatten_retimed_camera_keeps_motion_during_a_hold() {
    let scale = |clip: &TrackItem, t| clip.effect("motion").unwrap().f64_at("scale", clip.effect_time_at(t));
    for reverse in [false, true] {
        for hold in [true, false] {
            let (outer, camera, piece) = flatten_camera(reverse, Some(hold));
            for t in [f(200), f(212), f(223)] {
                assert_eq!(piece.source_time_at(t), f(160));
                assert_eq!(scale(&piece, t), scale(&camera, outer.source_time_at(t)), "flatten moved Motion keys during a frame hold");
            }
        }
    }
}

// regressions/issue-flatten-outer-effects
#[test]
fn flatten_outer_effects_keep_their_time_on_each_camera_piece() {
    use kition_film_project::{Interpolation, Mask, MaskPath, ParamValue, find_effect};

    let mut fx = Fx::new();
    let mut outer = fx.item(100, 24, 10);
    outer.multicam = Some(multicam::default_sel(0));
    let mut opacity = find_effect("opacity").unwrap().instance();
    opacity.param_mut("opacity").unwrap().value = ParamValue::Float(0.5);
    let mut blur = find_effect("gaussianBlur").unwrap().instance();
    let amount = blur.param_mut("blurriness").unwrap();
    amount.put_keyframe(f(10), ParamValue::Float(2.0));
    amount.put_keyframe(f(34), ParamValue::Float(8.0));
    amount.keyframes[0].interp = Interpolation::EaseOut;
    amount.keyframes[0].out_influence = 0.6;
    let mut mask = Mask::new("Window", MaskPath::rect(0.0, 0.0, 30.0, 30.0));
    mask.feather.put_keyframe(f(10), ParamValue::Float(0.0));
    mask.feather.put_keyframe(f(34), ParamValue::Float(24.0));
    blur.masks.push(mask);
    outer.effects = vec![opacity, blur];
    for (start, reverse) in [(0, false), (20, true)] {
        let mut camera = fx.item(start, 20, 60);
        camera.reverse = reverse;
        camera.speed = 1.5;
        camera.effects = vec![find_effect("motion").unwrap().instance(), find_effect("opacity").unwrap().instance()];
        fx.seq.video_tracks[0].items.push(camera);
    }
    let track = &fx.seq.video_tracks[0];
    let pieces = multicam::flatten_items(&outer, track, &mut Fx::ctx(&mut fx.next), &mut HashMap::new()).unwrap();
    assert_eq!(pieces.len(), 2);
    let original = outer.effect("gaussianBlur").unwrap();
    for piece in pieces {
        let copied = piece.effect("gaussianBlur").unwrap();
        for frame in 0..R.frame_at(piece.duration) {
            let t = piece.start + f(frame);
            let (before, after) = (outer.effect_time_at(t), piece.effect_time_at(t));
            assert_eq!(piece.effect("opacity").unwrap().f64_at("opacity", after), 0.5);
            assert!((original.f64_at("blurriness", before) - copied.f64_at("blurriness", after)).abs() < 1e-6);
            assert!((original.masks[0].feather.f64_at(before) - copied.masks[0].feather.f64_at(after)).abs() < 1e-6);
        }
    }
}

#[test]
fn flatten_outer_effects_keep_a_position_change_on_its_own() {
    use kition_film_project::{ParamValue, find_effect, resolve_auto_points};

    let mut fx = Fx::new();
    let mut outer = fx.item(0, 24, 0);
    let mut camera = fx.item(0, 24, 0);
    camera.reverse = true;
    let mut motion = find_effect("motion").unwrap().instance();
    resolve_auto_points(&mut motion, (320, 180), (320, 180));
    camera.effects.push(motion.clone());
    let mut position = motion.vec2_at("position", f(0));
    position.x += 25.0;
    motion.param_mut("position").unwrap().value = ParamValue::Vec2(position);
    outer.effects.push(motion);
    let track = &mut fx.seq.video_tracks[0];
    track.items.push(camera);
    let pieces = multicam::flatten_items(&outer, track, &mut Fx::ctx(&mut fx.next), &mut HashMap::new()).unwrap();
    assert_eq!(pieces[0].effect("motion").unwrap().vec2_at("position", f(0)), position);
}

#[test]
fn flatten_outer_effects_refuse_conflicting_motion_or_unrepresentable_keys() {
    use kition_film_project::{Interpolation, ParamValue, find_effect};

    let mut fx = Fx::new();
    let mut outer = fx.item(0, 24, 0);
    let mut motion = find_effect("motion").unwrap().instance();
    motion.param_mut("scale").unwrap().put_keyframe(f(0), ParamValue::Float(0.5));
    motion.param_mut("scale").unwrap().put_keyframe(f(12), ParamValue::Float(1.0));
    outer.effects.push(motion);
    let mut camera = fx.item(0, 24, 0);
    camera.reverse = true;
    let mut inner = find_effect("motion").unwrap().instance();
    inner.param_mut("rotation").unwrap().value = ParamValue::Float(30.0);
    camera.effects.push(inner);
    let track = &mut fx.seq.video_tracks[0];
    track.items.push(camera);
    assert!(multicam::flatten_items(&outer, track, &mut Fx::ctx(&mut fx.next), &mut HashMap::new()).is_err());
    track.items[0].effects[0] = find_effect("motion").unwrap().instance();
    track.items[0].frame_hold = Some(f(10));
    track.items[0].hold_filters = true;
    assert!(multicam::flatten_items(&outer, track, &mut Fx::ctx(&mut fx.next), &mut HashMap::new()).is_err());
    track.items[0].hold_filters = false;
    outer.effects[0].param_mut("scale").unwrap().keyframes[0].interp = Interpolation::Hold;
    assert!(multicam::flatten_items(&outer, track, &mut Fx::ctx(&mut fx.next), &mut HashMap::new()).is_err());
}

#[test]
fn flatten_outer_effects_refuse_a_mask_over_a_moved_camera_and_an_effect_that_runs_through_the_clip() {
    use kition_film_project::{Mask, MaskPath, ParamValue, find_effect};

    let mut fx = Fx::new();
    let mut outer = fx.item(0, 24, 0);
    let mut motion = find_effect("motion").unwrap().instance();
    motion.param_mut("scale").unwrap().value = ParamValue::Float(0.75);
    let mut camera = fx.item(0, 24, 0);
    camera.effects = vec![motion];
    fx.seq.video_tracks[0].items.push(camera);
    let flatten = |fx: &mut Fx, outer: &TrackItem| {
        let track = fx.seq.video_tracks[0].clone();
        multicam::flatten_items(outer, &track, &mut Fx::ctx(&mut fx.next), &mut HashMap::new())
    };
    let mut blur = find_effect("gaussianBlur").unwrap().instance();
    outer.effects = vec![blur.clone()];
    assert_eq!(flatten(&mut fx, &outer).unwrap()[0].effect("motion").unwrap().f64_at("scale", f(0)), 0.75);
    blur.masks.push(Mask::new("Window", MaskPath::rect(0.0, 0.0, 30.0, 30.0)));
    outer.effects = vec![blur.clone()];
    assert!(flatten(&mut fx, &outer).is_err());
    // The clip's own Motion moves the mask as before.
    let moved = std::mem::take(&mut fx.seq.video_tracks[0].items[0].effects);
    outer.effects = [moved.clone(), vec![blur]].concat();
    assert_eq!(flatten(&mut fx, &outer).unwrap()[0].effects.iter().filter(|e| !e.masks.is_empty()).count(), 1);
    fx.seq.video_tracks[0].items[0].effects = moved;

    outer.effects = vec![find_effect("strobe").unwrap().instance()];
    assert!(flatten(&mut fx, &outer).is_ok(), "one camera for the whole clip");
    let mut later = fx.item(12, 12, 0);
    later.effects.clear();
    let track = &mut fx.seq.video_tracks[0];
    track.items[0].duration = f(12);
    track.items.push(later);
    assert!(flatten(&mut fx, &outer).is_err());
    outer.effects = vec![find_effect("vrDigitalGlitch").unwrap().instance()];
    assert!(flatten(&mut fx, &outer).is_err());
    outer.effects = vec![find_effect("vrBlur").unwrap().instance()];
    assert!(flatten(&mut fx, &outer).is_ok(), "it looks the same on every part of the clip");
    outer.effects = vec![find_effect("strobe").unwrap().instance()];
    outer.effects[0].enabled = false;
    assert_eq!(flatten(&mut fx, &outer).unwrap().len(), 2);
}

// regressions/issue-flatten-a-timed-camera
#[test]
fn flatten_refuses_a_part_of_a_camera_whose_effect_runs_through_its_clip() {
    use kition_film_project::find_effect;

    let mut fx = Fx::new();
    let mut camera = fx.item(12, 48, 0);
    camera.effects = vec![find_effect("strobe").unwrap().instance()];
    fx.seq.video_tracks[0].items.push(camera);
    let flatten = |fx: &mut Fx, start: i64, frames: i64| {
        let outer = fx.item(0, frames, start);
        let track = fx.seq.video_tracks[0].clone();
        multicam::flatten_items(&outer, &track, &mut Fx::ctx(&mut fx.next), &mut HashMap::new())
    };
    let whole = flatten(&mut fx, 0, 72).unwrap();
    assert_eq!((whole.len(), whole[0].range()), (1, TimeRange::new(f(12), f(48))));
    for (start, frames) in [(20, 40), (0, 40), (20, 20)] {
        let refused = flatten(&mut fx, start, frames).unwrap_err().to_string();
        assert!(refused.contains("Strobe"), "{start}+{frames}: {refused}");
    }
    fx.seq.video_tracks[0].items[0].effects[0].enabled = false;
    assert_eq!(flatten(&mut fx, 20, 40).unwrap().len(), 1, "an effect that is off changes no picture");
    fx.seq.video_tracks[0].items[0].effects = vec![find_effect("gaussianBlur").unwrap().instance()];
    assert_eq!(flatten(&mut fx, 20, 40).unwrap().len(), 1, "it looks the same on every part of the clip");
}

// A clip at frames 10..30 with a four-frame fade in and a six-frame fade out.
fn faded_clip(fx: &mut Fx, track: TrackId, effect: &str) -> ClipId {
    let clip = fx.put(track, 10, 20, 10);
    let fade = |id, start, duration, from, to| Transition {
        id: TransitionId(id),
        effect: kition_film_project::find_effect(effect).unwrap().instance(),
        start: f(start),
        duration: f(duration),
        from,
        to,
        align: Default::default(),
        reverse: false,
    };
    fx.seq.track_mut(track).unwrap().transitions = vec![fade(clip.0, 10, 4, None, Some(clip)), fade(clip.0 + 1, 24, 6, Some(clip), None)];
    fx.next += 1;
    clip
}

fn fade_ranges(fx: &Fx, track: TrackId) -> Vec<(i64, i64)> {
    fx.seq.track(track).unwrap().transitions.iter().map(|tr| (R.frame_at(tr.start), R.frame_at(tr.end()))).collect()
}

#[test]
fn resize_clip_fades_regular_trim() {
    let mut fx = Fx::new();
    let a1 = fx.a(0);
    let clip = faded_clip(&mut fx, a1, "constantGain");
    let next = fx.put(a1, 40, 10, 0);
    let track = fx.seq.track_mut(a1).unwrap();
    let mut other = track.transitions[0].clone();
    other.id = TransitionId(1);
    other.to = Some(next);
    other.start = f(40);
    track.transitions.push(other.clone());
    let mut n = fx.next;
    trim(&mut fx.seq, clip, Edge::In, TrimMode::Regular, f(3), &mut Fx::ctx(&mut n)).unwrap();
    trim(&mut fx.seq, clip, Edge::Out, TrimMode::Regular, -f(4), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(fade_ranges(&fx, a1), vec![(13, 17), (20, 26), (40, 44)], "trim both audio edges");
    assert_eq!(fx.seq.track(a1).unwrap().transitions[2], other);
}

#[test]
fn resize_clip_fades_rate_stretch() {
    let mut fx = Fx::new();
    let v1 = fx.v(0);
    let clip = faded_clip(&mut fx, v1, "crossDissolve");
    let mut n = fx.next;
    rate_stretch(&mut fx.seq, clip, Edge::In, -f(3), &mut Fx::ctx(&mut n)).unwrap();
    rate_stretch(&mut fx.seq, clip, Edge::Out, f(5), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(fade_ranges(&fx, v1), vec![(7, 11), (29, 35)], "stretch both video edges");
}

#[test]
fn resize_clip_fades_speed_without_ripple() {
    let mut fx = Fx::new();
    let (a1, v1) = (fx.a(0), fx.v(0));
    let audio = faded_clip(&mut fx, a1, "constantGain");
    let video = faded_clip(&mut fx, v1, "crossDissolve");
    let mut n = fx.next;
    set_speed_group(&mut fx.seq, &[audio, video], 4.0, true, false, &mut Fx::ctx(&mut n)).unwrap();
    for track in [a1, v1] {
        assert_eq!(fx.spans(track), vec![(10, 5)]);
        assert_eq!(fade_ranges(&fx, track), vec![(10, 12), (12, 15)], "fit both fades inside five frames");
    }
}

#[test]
fn rate_stretch_and_speed() {
    let mut fx = Fx::new();
    let v1 = fx.v(0);
    let a = fx.put(v1, 0, 10, 0);
    let mut n = fx.next;
    let s = rate_stretch(&mut fx.seq, a, Edge::Out, f(10), &mut Fx::ctx(&mut n)).unwrap();
    assert!((s - 0.5).abs() < 1e-9);
    set_speed(&mut fx.seq, a, 2.0, false, true, &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(fx.spans(v1), vec![(0, 5)]);
}

#[test]
fn speed_on_a_linked_group_ripples_once() {
    // V1: a [0,10), b [10,20). A1: a's sound [0,10), b's sound [10,20).
    let build = |sound_len: i64| {
        let mut fx = Fx::new();
        let (v1, a1) = (fx.v(0), fx.a(0));
        let a = fx.put(v1, 0, 10, 0);
        fx.put(v1, 10, 10, 0);
        let sound = fx.put(a1, 0, sound_len, 0);
        fx.put(a1, sound_len, 10, 0);
        (fx, a, sound)
    };
    for (speed, picture, later) in [(0.5, (0, 20), (20, 10)), (2.0, (0, 5), (5, 10))] {
        let (mut fx, a, sound) = build(10);
        let mut n = fx.next;
        set_speed_group(&mut fx.seq, &[a, sound], speed, false, true, &mut Fx::ctx(&mut n)).unwrap();
        assert_eq!((fx.spans(fx.v(0)), fx.spans(fx.a(0))), (vec![picture, later], vec![picture, later]), "{speed}");
    }
    // a split edit: the sound is 4 longer. Later clips move by the larger change, on both tracks.
    let (mut fx, a, sound) = build(14);
    let mut n = fx.next;
    set_speed_group(&mut fx.seq, &[a, sound], 0.5, false, true, &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!((fx.spans(fx.v(0)), fx.spans(fx.a(0))), (vec![(0, 20), (24, 10)], vec![(0, 28), (28, 10)]));
    let (mut fx, a, sound) = build(14);
    let mut n = fx.next;
    set_speed_group(&mut fx.seq, &[a, sound], 2.0, false, true, &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!((fx.spans(fx.v(0)), fx.spans(fx.a(0))), (vec![(0, 5), (5, 10)], vec![(0, 7), (9, 10)]));
    fx.seq.check().unwrap();
    // two clips of one track are not one group; a missing clip changes nothing
    let (mut fx, a, _) = build(10);
    let b = fx.seq.video_tracks[0].items[1].id;
    let before = fx.seq.clone();
    let mut n = fx.next;
    assert!(set_speed_group(&mut fx.seq, &[a, b], 2.0, false, true, &mut Fx::ctx(&mut n)).is_err());
    assert!(set_speed_group(&mut fx.seq, &[a, ClipId(1)], 2.0, false, true, &mut Fx::ctx(&mut n)).is_err());
    assert_eq!(fx.seq, before);
}

/// Changes the speed of groups of clips with a ripple, as the command does.
fn ripple_speed(fx: &mut Fx, groups: &[Vec<ClipId>], speed: f64) {
    set_speed_groups(&mut fx.seq, groups, speed, false, true, &mut Fx::ctx(&mut fx.next)).unwrap();
}

// regressions/issue-speed-of-several-clips
#[test]
fn clips_that_end_together_move_the_later_ones_once() {
    // V1 and V2: a clip up to 10, then another. A1 is sync-locked.
    for (speed, long) in [(0.5, 20), (2.0, 5)] {
        let mut fx = Fx::new();
        let (v1, v2, a1) = (fx.v(0), fx.v(1), fx.a(0));
        let (one, two) = (fx.put(v1, 0, 10, 0), fx.put(v2, 0, 10, 0));
        for track in [v1, v2, a1] {
            fx.put(track, 10, 5, 0);
        }
        let before = fx.seq.clone();
        for order in [[one, two], [two, one]] {
            fx.seq = before.clone();
            ripple_speed(&mut fx, &order.map(|clip| vec![clip]), speed);
            assert_eq!((fx.spans(v1), fx.spans(v2)), (vec![(0, long), (long, 5)], vec![(0, long), (long, 5)]), "{speed}");
            assert_eq!(fx.spans(a1), [(long, 5)], "{speed}");
        }
    }
    // A picture with its sound, and a title over them on a track without sync lock.
    let mut fx = Fx::new();
    let (v1, v2, a1, a2) = (fx.v(0), fx.v(1), fx.a(0), fx.a(1));
    fx.seq.track_mut(v2).unwrap().sync_lock = false;
    let groups = [vec![fx.put(v1, 0, 10, 0), fx.put(a1, 0, 10, 0)], vec![fx.put(v2, 0, 10, 0)]];
    for track in [v1, v2, a2] {
        fx.put(track, 10, 5, 0);
    }
    ripple_speed(&mut fx, &groups, 0.5);
    assert_eq!((fx.spans(v1), fx.spans(v2)), (vec![(0, 20), (20, 5)], vec![(0, 20), (20, 5)]));
    assert_eq!((fx.spans(a1), fx.spans(a2)), (vec![(0, 20)], vec![(20, 5)]));
    // The second group fails: the first one keeps its speed too.
    let before = fx.seq.clone();
    let mut next = fx.next;
    let failed = set_speed_groups(&mut fx.seq, &[groups[1].clone(), vec![ClipId(1)]], 0.25, false, true, &mut Fx::ctx(&mut next));
    assert!(matches!(failed, Err(EditError::NoItem(ClipId(1)))), "{failed:?}");
    assert_eq!(fx.seq, before);
}

/// Clips on one track, clips that end at different times and clips that change by different lengths: one after the
/// other, as they are given.
// regressions/issue-speed-of-several-clips
#[test]
fn other_clips_change_their_speed_one_after_the_other() {
    let mut fx = Fx::new();
    let (v1, v2) = (fx.v(0), fx.v(1));
    let clips = [fx.put(v1, 0, 10, 0), fx.put(v1, 10, 10, 0), fx.put(v2, 20, 10, 0)];
    fx.put(v1, 30, 5, 0);
    ripple_speed(&mut fx, &clips.map(|clip| vec![clip]), 0.5);
    assert_eq!((fx.spans(v1), fx.spans(v2)), (vec![(0, 20), (20, 20), (60, 5)], vec![(40, 20)]));

    // Two end together and change by the same length, the third does not.
    let mut fx = Fx::new();
    let (v1, v2, v3) = (fx.v(0), fx.v(1), fx.v(2));
    let clips = [fx.put(v1, 4, 8, 0), fx.put(v2, 4, 8, 0), fx.put(v3, 0, 10, 0)];
    fx.put(v1, 16, 4, 0);
    ripple_speed(&mut fx, &clips.map(|clip| vec![clip]), 2.0);
    assert_eq!((fx.spans(v1), fx.spans(v2), fx.spans(v3)), (vec![(4, 4), (8, 4)], vec![(4, 4)], vec![(0, 5)]));

    // They end together and change by different lengths: the fade at the cut stays.
    let mut fx = Fx::new();
    let (v1, v2) = (fx.v(0), fx.v(1));
    let clips = [fx.put(v1, 0, 8, 0), fx.put(v2, 4, 4, 0)];
    let next = fx.put(v1, 8, 4, 0);
    fx.seq.track_mut(v1).unwrap().transitions = vec![fade(1, 7, 2, Some(clips[0]), Some(next))];
    ripple_speed(&mut fx, &clips.map(|clip| vec![clip]), 2.0);
    assert_eq!((fx.spans(v1), fx.spans(v2)), (vec![(0, 4), (4, 4)], vec![(4, 2)]));
    assert_eq!(fade_ranges(&fx, v1), [(3, 5)]);

    // The same without sync lock: each track follows its own clip.
    let mut fx = Fx::new();
    let (v1, v2) = (fx.v(0), fx.v(1));
    let clips = [fx.put(v1, 0, 20, 0), fx.put(v2, 10, 10, 0)];
    fx.put(v1, 20, 5, 0);
    let next = fx.put(v2, 20, 5, 0);
    for track in [v1, v2] {
        fx.seq.track_mut(track).unwrap().sync_lock = false;
    }
    fx.seq.track_mut(v2).unwrap().transitions = vec![fade(1, 19, 2, Some(clips[1]), Some(next))];
    ripple_speed(&mut fx, &clips.map(|clip| vec![clip]), 0.5);
    assert_eq!((fx.spans(v1), fx.spans(v2)), (vec![(0, 40), (40, 5)], vec![(10, 20), (30, 5)]));
    assert_eq!(fade_ranges(&fx, v2), [(29, 31)]);
}

#[test]
fn move_with_insert_and_overwrite() {
    let mut fx = Fx::new();
    let (v1, v2) = (fx.v(0), fx.v(1));
    let a = fx.put(v1, 0, 10, 0);
    fx.put(v2, 0, 30, 0);
    let mut n = fx.next;
    move_items(&mut fx.seq, &[(a, v2, f(5))], false, &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(fx.spans(v1), vec![]);
    assert_eq!(fx.spans(v2), vec![(0, 5), (5, 10), (15, 15)]);
}

#[test]
fn a_move_off_a_locked_track_or_of_one_clip_twice_is_refused() {
    let mut fx = Fx::new();
    let (v1, v2, a1) = (fx.v(0), fx.v(1), fx.a(0));
    let v = fx.put(v1, 0, 10, 0);
    let sound = fx.put(a1, 0, 10, 0);
    fx.seq.track_mut(a1).unwrap().locked = true;
    let before = fx.seq.clone();
    let mut n = fx.next;
    let a2 = fx.a(1);
    for insert in [false, true] {
        let moved = move_items(&mut fx.seq, &[(v, v2, f(5)), (sound, a2, f(5))], insert, &mut Fx::ctx(&mut n));
        assert!(matches!(moved, Err(EditError::Locked)));
        assert_eq!(fx.seq, before, "a refused move changes nothing");
        assert!(move_items(&mut fx.seq, &[(v, v1, f(5)), (v, v2, f(40))], insert, &mut Fx::ctx(&mut n)).is_err());
        assert_eq!(fx.seq, before, "a clip has one place");
    }
}

#[test]
fn copy_leaves_the_originals_and_links_copies_to_each_other() {
    let mut fx = Fx::new();
    let (v1, v2, a1) = (fx.v(0), fx.v(1), fx.a(0));
    let v = fx.put(v1, 0, 10, 0);
    let a = fx.put(a1, 0, 10, 0);
    let lone = fx.put(v2, 40, 5, 0);
    for (track, id) in [(v1, v), (a1, a)] {
        let clip = fx.seq.track_mut(track).unwrap().items.iter_mut().find(|i| i.id == id).unwrap();
        clip.link = Some(7);
        clip.group = Some(9);
    }
    // the fixture's `next` is the last id it gave out
    let mut n = fx.next + 1;
    let ids = copy_items(&mut fx.seq, &[(v, v1, f(20)), (a, a1, f(20)), (lone, v2, f(0)), (lone, v2, f(10))], false, &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(ids.len(), 4);
    assert!(ids.iter().all(|id| ![v, a, lone].contains(id)), "copies have new ids");
    // the originals stay; each entry made a copy, even of the same source
    assert_eq!(fx.spans(v1), vec![(0, 10), (20, 10)]);
    assert_eq!(fx.spans(a1), vec![(0, 10), (20, 10)]);
    assert_eq!(fx.spans(v2), vec![(0, 5), (10, 5), (40, 5)]);
    let found = |id: ClipId| fx.seq.find_item(id).unwrap().1.clone();
    let (cv, ca) = (found(ids[0]), found(ids[1]));
    assert_eq!(cv.link, ca.link, "the two copies are linked to each other");
    assert!(cv.link.is_some() && cv.link != Some(7), "not to the originals");
    assert!(cv.group.is_some() && cv.group == ca.group && cv.group != Some(9));
    assert_eq!(found(v).link, Some(7));
    // a copy of one side of a link alone is not linked
    let mut n = (fx.next + 1).max(n);
    let one = copy_items(&mut fx.seq, &[(v, v2, f(60))], false, &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(fx.seq.find_item(one[0]).unwrap().1.link, None);
}

#[test]
fn copy_refuses_locked_or_missing_destinations_and_unknown_clips() {
    let mut fx = Fx::new();
    let (v1, v2) = (fx.v(0), fx.v(1));
    let c = fx.put(v1, 0, 10, 0);
    fx.seq.track_mut(v2).unwrap().locked = true;
    let before = fx.seq.clone();
    let mut n = fx.next + 1;
    assert!(matches!(copy_items(&mut fx.seq, &[(c, v2, f(0))], false, &mut Fx::ctx(&mut n)), Err(EditError::Locked)));
    assert!(copy_items(&mut fx.seq, &[(c, TrackId(999_999), f(0))], false, &mut Fx::ctx(&mut n)).is_err());
    assert!(copy_items(&mut fx.seq, &[(ClipId(999_999), v1, f(0))], false, &mut Fx::ctx(&mut n)).is_err());
    assert!(copy_items(&mut fx.seq, &[], true, &mut Fx::ctx(&mut n)).is_err());
    assert_eq!(fx.seq, before, "a refused copy changes nothing");
    // a copy before zero lands at zero; an insert copy pushes what is there
    let ids = copy_items(&mut fx.seq, &[(c, v1, Tick(-5))], true, &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(fx.seq.find_item(ids[0]).unwrap().1.start, Tick::ZERO);
    assert_eq!(fx.spans(v1), vec![(0, 10), (10, 10)]);
}

#[derive(Debug, Clone)]
enum Op {
    Over(usize, i64, i64),
    Ins(usize, i64, i64),
    Razor(i64),
    Extract(i64, i64),
    TrimOut(usize, i64),
    Ripple(usize),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0usize..3, 0i64..200, 1i64..50).prop_map(|(t, s, d)| Op::Over(t, s, d)),
        (0usize..3, 0i64..200, 1i64..50).prop_map(|(t, s, d)| Op::Ins(t, s, d)),
        (0i64..250).prop_map(Op::Razor),
        (0i64..200, 1i64..30).prop_map(|(s, d)| Op::Extract(s, d)),
        (0usize..20, -20i64..20).prop_map(|(i, d)| Op::TrimOut(i, d)),
        (0usize..20).prop_map(Op::Ripple),
    ]
}

proptest! {
    #[test]
    fn never_overlaps(ops in proptest::collection::vec(op(), 1..40)) {
        let mut fx = Fx::new();
        let tracks = [fx.v(0), fx.v(1), fx.a(0)];
        for o in ops {
            let mut n = fx.next;
            match o {
                Op::Over(t, s, d) => { let it = fx.item(s, d, 0); n = fx.next; let _ = overwrite(&mut fx.seq, vec![(tracks[t], it)], &mut Fx::ctx(&mut n)); }
                Op::Ins(t, s, d) => { let it = fx.item(s, d, 0); n = fx.next; let _ = insert(&mut fx.seq, vec![(tracks[t], it)], &mut Fx::ctx(&mut n)); }
                Op::Razor(t) => { razor(&mut fx.seq, &[], f(t), &mut Fx::ctx(&mut n)); }
                Op::Extract(s, d) => { extract(&mut fx.seq, &[tracks[0]], TimeRange::new(f(s), f(d)), &mut Fx::ctx(&mut n)); }
                Op::TrimOut(i, d) => {
                    let ids: Vec<ClipId> = fx.seq.all_tracks().flat_map(|t| t.items.iter().map(|x| x.id)).collect();
                    if let Some(c) = ids.get(i) { let _ = trim(&mut fx.seq, *c, Edge::Out, TrimMode::Regular, f(d), &mut Fx::ctx(&mut n)); }
                }
                Op::Ripple(i) => {
                    let ids: Vec<ClipId> = fx.seq.all_tracks().flat_map(|t| t.items.iter().map(|x| x.id)).collect();
                    if let Some(c) = ids.get(i) { let _ = ripple_delete_items(&mut fx.seq, &[*c]); }
                }
            }
            fx.next = fx.next.max(n);
            prop_assert!(fx.seq.check().is_ok(), "{:?}", fx.seq.check());
            for t in fx.seq.all_tracks() { for i in &t.items { prop_assert!(i.start >= Tick::ZERO); } }
        }
    }

    #[test]
    fn insert_then_extract_is_identity(s in 0i64..100, d in 1i64..40) {
        let mut fx = Fx::new();
        let (v1, a1) = (fx.v(0), fx.a(0));
        fx.put(v1, 0, 60, 0);
        fx.put(v1, 70, 30, 100);
        fx.put(a1, 10, 80, 0);
        let before: Vec<Vec<(i64, i64)>> = [v1, a1].iter().map(|t| fx.spans(*t)).collect();
        let it = fx.item(s, d, 0);
        let mut n = fx.next;
        insert(&mut fx.seq, vec![(v1, it)], &mut Fx::ctx(&mut n)).unwrap();
        extract(&mut fx.seq, &[v1], TimeRange::new(f(s), f(d)), &mut Fx::ctx(&mut n));
        // content ranges are identical after merging split pieces
        for (k, t) in [v1, a1].iter().enumerate() {
            let merged = merge(fx.spans(*t));
            prop_assert_eq!(merged, merge(before[k].clone()));
        }
    }
}

fn merge(v: Vec<(i64, i64)>) -> Vec<(i64, i64)> {
    let mut out: Vec<(i64, i64)> = Vec::new();
    for (s, d) in v {
        if let Some(last) = out.last_mut()
            && last.0 + last.1 == s
        {
            last.1 += d;
            continue;
        }
        out.push((s, d));
    }
    out
}

#[test]
fn unused_kind_import() {
    let _ = TrackKind::Video;
}

#[test]
fn hostile_speeds_are_refused_or_clamped_never_overflow() {
    // a tiny speed used to saturate the new duration to i64::MAX, then the ripple shift overflowed
    for speed in [1e-7, 1e-300, f64::MIN_POSITIVE, f64::NAN, f64::INFINITY, -1.0, 0.0] {
        let mut fx = Fx::new();
        let v1 = fx.v(0);
        let a = fx.put(v1, 0, 10, 10);
        let _b = fx.put(v1, 10, 10, 10);
        let before = fx.seq.clone();
        let mut n = fx.next;
        let r = set_speed_group(&mut fx.seq, &[a], speed, false, true, &mut Fx::ctx(&mut n));
        match r {
            Ok(()) => fx.seq.check().unwrap(),
            Err(_) => assert_eq!(format!("{:?}", fx.seq), format!("{before:?}"), "{speed}: a refused edit changes nothing"),
        }
    }
}

#[test]
fn shorter_head_into_an_l_cut_keeps_the_earlier_sound_where_it_is() {
    // V1: a [0,10), b [10,20), c [20,30). a's sound on sync-locked A1 runs 3 into b: [0,13) (an L
    // cut). b loses 3 at its head: a never moves, so its sound stays and the L cut still ends at 13.
    let mut fx = Fx::new();
    let (v1, a1) = (fx.v(0), fx.a(0));
    let a = fx.put(v1, 0, 10, 0);
    let b = fx.put(v1, 10, 10, 0);
    fx.put(v1, 20, 10, 0);
    let a_sound = fx.put(a1, 0, 13, 0);
    for x in [a, a_sound] {
        fx.seq.find_item_mut(x).unwrap().1.link = Some(7);
    }
    let mut n = fx.next;
    ripple_trim_group(&mut fx.seq, &[b], Edge::In, f(3), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!((fx.spans(v1), fx.spans(a1)), (vec![(0, 10), (10, 7), (17, 10)], vec![(0, 13)]));
    fx.seq.check().unwrap();

    // later material on A1 moves up with the pictures; landing on the L cut's sound refuses
    let later = fx.put(a1, 15, 5, 0);
    assert!(matches!(ripple_trim_group(&mut fx.seq, &[b], Edge::In, f(3), &mut Fx::ctx(&mut n)), Err(EditError::SyncLockConflict(_))));
    assert_eq!(fx.spans(a1), vec![(0, 13), (15, 5)], "unchanged on failure");
    fx.seq.find_item_mut(later).unwrap().1.start = f(20);
    ripple_trim_group(&mut fx.seq, &[b], Edge::In, f(2), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!((fx.spans(v1), fx.spans(a1)), (vec![(0, 10), (10, 5), (15, 10)], vec![(0, 13), (18, 5)]));

    // unlinked material across the cut (a music bed) still refuses
    let mut fx = Fx::new();
    let (v1, a1) = (fx.v(0), fx.a(0));
    fx.put(v1, 0, 10, 0);
    let b = fx.put(v1, 10, 10, 0);
    fx.put(a1, 0, 13, 0);
    let mut n = fx.next;
    assert!(matches!(ripple_trim_group(&mut fx.seq, &[b], Edge::In, f(3), &mut Fx::ctx(&mut n)), Err(EditError::SyncLockConflict(_))));
    // so does a link with no partner left
    fx.seq.track_mut(a1).unwrap().items[0].link = Some(9);
    assert!(matches!(ripple_trim_group(&mut fx.seq, &[b], Edge::In, f(3), &mut Fx::ctx(&mut n)), Err(EditError::SyncLockConflict(_))));

    // a linked cutaway across the cut whose own partner reaches past it too is no L cut: it refuses
    let mut fx = Fx::new();
    let (v1, v2, a1) = (fx.v(0), fx.v(1), fx.a(0));
    fx.put(v1, 0, 10, 0);
    let b = fx.put(v1, 10, 10, 0);
    fx.put(v1, 20, 10, 0);
    let x = fx.put(v2, 5, 20, 0);
    let xs = fx.put(a1, 5, 20, 0);
    for c in [x, xs] {
        fx.seq.find_item_mut(c).unwrap().1.link = Some(7);
    }
    let mut n = fx.next;
    assert!(matches!(ripple_trim_group(&mut fx.seq, &[b], Edge::In, f(3), &mut Fx::ctx(&mut n)), Err(EditError::SyncLockConflict(_))));
}

#[test]
fn shorter_head_closes_the_stretch_after_the_cut_on_sync_locked_tracks() {
    // V1: a [0,10), b [10,20). a's sound on sync-locked A1 runs up to the cut: [0,10). b loses 3 at
    // its head; the stretch that closes is [10,13), where A1 is empty, so nothing refuses.
    for group in [false, true] {
        let mut fx = Fx::new();
        let (v1, a1) = (fx.v(0), fx.a(0));
        fx.put(v1, 0, 10, 0);
        let b = fx.put(v1, 10, 10, 0);
        fx.put(v1, 20, 10, 0);
        fx.put(a1, 0, 10, 0);
        let later = fx.put(a1, 20, 5, 0);
        let mut n = fx.next;
        if group {
            ripple_trim_group(&mut fx.seq, &[b], Edge::In, f(3), &mut Fx::ctx(&mut n)).unwrap();
        } else {
            trim(&mut fx.seq, b, Edge::In, TrimMode::Ripple, f(3), &mut Fx::ctx(&mut n)).unwrap();
        }
        assert_eq!((fx.spans(v1), fx.spans(a1)), (vec![(0, 10), (10, 7), (17, 10)], vec![(0, 10), (17, 5)]), "group {group}");
        // material inside the stretch that closes still refuses
        fx.seq.find_item_mut(later).unwrap().1.start = f(11);
        let r = if group {
            ripple_trim_group(&mut fx.seq, &[b], Edge::In, f(2), &mut Fx::ctx(&mut n))
        } else {
            trim(&mut fx.seq, b, Edge::In, TrimMode::Ripple, f(2), &mut Fx::ctx(&mut n))
        };
        assert!(matches!(r, Err(EditError::SyncLockConflict(_))), "group {group}");
    }
    // a clip on a sync-locked track that starts at the cut stays put while the pictures after it move
    // up: only the stretch after the cut sees it (the old stretch, before the cut, let it through)
    for group in [false, true] {
        let mut fx = Fx::new();
        let (v1, a1) = (fx.v(0), fx.a(0));
        fx.put(v1, 0, 10, 0);
        let b = fx.put(v1, 10, 10, 0);
        fx.put(v1, 20, 10, 0);
        fx.put(a1, 10, 5, 0);
        let mut n = fx.next;
        let r = if group {
            ripple_trim_group(&mut fx.seq, &[b], Edge::In, f(3), &mut Fx::ctx(&mut n))
        } else {
            trim(&mut fx.seq, b, Edge::In, TrimMode::Ripple, f(3), &mut Fx::ctx(&mut n))
        };
        assert!(matches!(r, Err(EditError::SyncLockConflict(_))), "group {group}");
        assert_eq!(fx.spans(v1), vec![(0, 10), (10, 10), (20, 10)], "unchanged on failure");
    }
}

fn dissolve_at(fx: &mut Fx, track: TrackId, from: ClipId, to: ClipId, cut: i64) {
    fx.next += 1;
    fx.seq.track_mut(track).unwrap().transitions.push(Transition {
        id: TransitionId(fx.next),
        effect: kition_film_project::find_effect("crossDissolve").unwrap().instance(),
        start: f(cut - 2),
        duration: f(4),
        from: Some(from),
        to: Some(to),
        align: Default::default(),
        reverse: false,
    });
}

#[test]
fn transition_clip_bounds_roll_near_the_start() {
    let mut fx = Fx::new();
    let v = fx.v(0);
    let a = fx.put(v, 0, 10, 10);
    let b = fx.put(v, 10, 10, 10);
    dissolve_at(&mut fx, v, a, b, 10);
    let mut n = fx.next;
    roll(&mut fx.seq, a, b, -f(9), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(fx.spans(v), vec![(0, 1), (1, 19)]);
    let tr = &fx.seq.track(v).unwrap().transitions[0];
    assert_eq!((tr.start, tr.end()), (f(0), f(3)), "roll must not start the dissolve before frame zero");
    assert_eq!(tr.progress(f(0)), 0.0);
}

#[test]
fn transition_clip_bounds_slide_before_another_shot() {
    let mut fx = Fx::new();
    let v = fx.v(0);
    let a = fx.put(v, 0, 10, 10);
    let b = fx.put(v, 10, 10, 10);
    let c = fx.put(v, 20, 10, 10);
    fx.put(v, 30, 10, 10);
    dissolve_at(&mut fx, v, a, b, 10);
    dissolve_at(&mut fx, v, b, c, 20);
    let mut n = fx.next;
    slide(&mut fx.seq, b, f(9), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(fx.spans(v), vec![(0, 19), (19, 10), (29, 1), (30, 10)]);
    let transitions = &fx.seq.track(v).unwrap().transitions;
    assert_eq!((transitions[0].start, transitions[0].end()), (f(17), f(21)));
    assert_eq!((transitions[1].start, transitions[1].end()), (f(27), f(30)), "slide must leave the next shot clear");
    assert!(!transitions[1].range().contains(f(30)));
}

#[test]
fn transition_clip_bounds_neighbouring_roll() {
    let mut fx = Fx::new();
    let v = fx.v(0);
    let a = fx.put(v, 0, 10, 10);
    let b = fx.put(v, 10, 10, 10);
    let c = fx.put(v, 20, 10, 10);
    dissolve_at(&mut fx, v, b, c, 20);
    let mut n = fx.next;
    roll(&mut fx.seq, a, b, f(9), &mut Fx::ctx(&mut n)).unwrap();
    let tr = &fx.seq.track(v).unwrap().transitions[0];
    assert_eq!((tr.start, tr.end()), (f(19), f(22)), "stationary cut must respect the new clip start");
    assert_eq!((tr.from, tr.to), (Some(b), Some(c)));
}

#[test]
fn transition_clip_bounds_ripple_trim() {
    let mut fx = Fx::new();
    let track = fx.a(0);
    let clip = faded_clip(&mut fx, track, "constantGain");
    let mut n = fx.next;
    trim(&mut fx.seq, clip, Edge::Out, TrimMode::Ripple, -f(15), &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(fade_ranges(&fx, track), vec![(10, 12), (12, 15)], "fit fades after a ripple trim");
}

#[test]
fn transition_clip_bounds_ripple_speed() {
    let mut fx = Fx::new();
    let track = fx.v(0);
    let clip = faded_clip(&mut fx, track, "crossDissolve");
    fx.put(track, 30, 10, 0);
    let mut n = fx.next;
    set_speed(&mut fx.seq, clip, 4.0, false, true, &mut Fx::ctx(&mut n)).unwrap();
    assert_eq!(fx.spans(track), vec![(10, 5), (15, 10)]);
    assert_eq!(fade_ranges(&fx, track), vec![(10, 12), (12, 15)], "fit fades after ripple speed change");
}

#[test]
fn ripple_delete_of_several_clips_moves_words_once() {
    let mut fx = Fx::new();
    let v = fx.v(0);
    let gone = [0, 4, 8].map(|at| fx.put(v, at, 1, 0));
    for at in [1, 5, 9] {
        fx.put(v, at, if at == 9 { 20 } else { 3 }, 0);
    }
    let cue = add_cue(&mut fx, 11, 12, "<00:00:00.500>sing");
    assert_eq!(ripple_delete_items(&mut fx.seq, &gone).unwrap().len(), 3);
    let cue = fx.seq.find_caption(cue).unwrap().1;
    assert_eq!((cue.start, cue.text.as_str()), (f(8), "<00:00:00.375>sing"), "three frames at 24 fps are exactly 125 ms");
}

#[test]
fn close_gap_on_a_locked_track_is_refused() {
    let mut fx = Fx::new();
    let v = fx.v(0);
    fx.put(v, 0, 24, 0);
    fx.put(v, 48, 24, 0);
    add_cue(&mut fx, 53, 10, "SEA");
    fx.seq.track_mut(v).unwrap().locked = true;
    let before = fx.seq.clone();
    assert_eq!(close_gap(&mut fx.seq, v, f(30)), Err(EditError::Locked));
    assert_eq!(fx.seq, before);
}

fn fade(id: u64, start: i64, duration: i64, from: Option<ClipId>, to: Option<ClipId>) -> Transition {
    Transition {
        id: TransitionId(id),
        effect: kition_film_project::find_effect("crossDissolve").unwrap().instance(),
        start: f(start),
        duration: f(duration),
        from,
        to,
        align: Default::default(),
        reverse: false,
    }
}

#[test]
fn joining_a_through_edit_keeps_the_dissolve_after_it() {
    let mut fx = Fx::new();
    let v = fx.v(0);
    let a = fx.put(v, 0, 48, 0);
    let b = fx.put(v, 48, 48, 200);
    fx.seq.track_mut(v).unwrap().transitions = vec![fade(1, 36, 24, Some(a), Some(b))];
    let before = fx.seq.clone();
    fx.next += 1;
    // The dissolve starts before the cut, so it still names the left piece.
    razor(&mut fx.seq, &[v], f(42), &mut Fx::ctx(&mut fx.next));
    assert_eq!(through::join_through_edits(&mut fx.seq, &[a]), 1);
    assert_eq!(fx.seq, before, "the dissolve to the next clip was lost");
}

#[test]
fn healing_a_camera_cut_removes_its_two_fades() {
    let mut fx = Fx::new();
    let v = fx.v(0);
    let a = fx.put(v, 0, 48, 0);
    fx.seq.find_item_mut(a).unwrap().1.multicam = Some(multicam::default_sel(0));
    fx.next += 1;
    let b = razor(&mut fx.seq, &[v], f(24), &mut Fx::ctx(&mut fx.next))[0];
    let outer = fade(3, 40, 8, Some(b), None);
    fx.seq.track_mut(v).unwrap().transitions = vec![fade(1, 18, 6, Some(a), None), fade(2, 24, 6, None, Some(b)), outer.clone()];
    multicam::heal_track(fx.seq.track_mut(v).unwrap(), TimeRange::from_bounds(f(0), f(48)));
    let kept = Transition { from: Some(a), ..outer };
    assert_eq!(fx.seq.track(v).unwrap().transitions, vec![kept]);
}

// A at 0..10 and B at 10..20, with a dissolve over their cut.
fn dissolved(fx: &mut Fx, track: TrackId) -> (ClipId, ClipId) {
    let a = fx.put(track, 0, 10, 20);
    let b = fx.put(track, 10, 10, 20);
    dissolve_at(fx, track, a, b, 10);
    (a, b)
}

#[test]
fn a_dissolve_goes_when_its_clips_no_longer_meet() {
    type Edit = fn(&mut Fx, ClipId, ClipId);
    let edits: [(&str, Edit, Vec<(i64, i64)>); 5] = [
        ("trim out", |fx, a, _| drop(trim(&mut fx.seq, a, Edge::Out, TrimMode::Regular, -f(4), &mut Fx::ctx(&mut 1))), vec![(0, 6), (10, 10)]),
        ("trim in", |fx, _, b| drop(trim(&mut fx.seq, b, Edge::In, TrimMode::Regular, f(1), &mut Fx::ctx(&mut 1))), vec![(0, 10), (11, 9)]),
        ("stretch", |fx, a, _| drop(rate_stretch(&mut fx.seq, a, Edge::Out, -f(3), &mut Fx::ctx(&mut 1))), vec![(0, 7), (10, 10)]),
        ("speed", |fx, a, _| set_speed(&mut fx.seq, a, 2.0, false, false, &mut Fx::ctx(&mut 1)).unwrap(), vec![(0, 5), (10, 10)]),
        (
            "uneven ripple speed",
            |fx, a, _| {
                let sound = fx.put(fx.a(0), 0, 14, 0);
                set_speed_group(&mut fx.seq, &[a, sound], 0.5, false, true, &mut Fx::ctx(&mut 1)).unwrap();
            },
            vec![(0, 20), (24, 10)],
        ),
    ];
    for (what, edit, spans) in edits {
        let mut fx = Fx::new();
        let v = fx.v(0);
        let (a, b) = dissolved(&mut fx, v);
        edit(&mut fx, a, b);
        assert_eq!(fx.spans(v), spans, "{what}");
        assert!(fx.seq.track(v).unwrap().transitions.is_empty(), "{what} left a dissolve over the gap");
    }
    // An edge away from the cut leaves it in place, on what is left of the clip.
    let mut fx = Fx::new();
    let v = fx.v(0);
    let (a, _) = dissolved(&mut fx, v);
    trim(&mut fx.seq, a, Edge::In, TrimMode::Regular, f(9), &mut Fx::ctx(&mut 1)).unwrap();
    assert_eq!(fade_ranges(&fx, v), vec![(9, 12)]);
}

#[test]
fn a_short_clip_shares_its_time_between_the_dissolves_at_its_ends() {
    let build = |fx: &mut Fx, track| {
        let (a, b) = dissolved(fx, track);
        let c = fx.put(track, 20, 10, 20);
        fx.seq.track_mut(track).unwrap().transitions = vec![fade(1, 6, 8, Some(a), Some(b)), fade(2, 16, 8, Some(b), Some(c))];
        (a, b)
    };
    for (rolled, picture) in [(8, vec![(14, 19), (19, 24)]), (9, vec![(15, 20), (20, 24)])] {
        let mut fx = Fx::new();
        let (v, s) = (fx.v(0), fx.a(0));
        for track in [v, s] {
            let (a, b) = build(&mut fx, track);
            roll(&mut fx.seq, a, b, f(rolled), &mut Fx::ctx(&mut 1)).unwrap();
        }
        assert_eq!(fade_ranges(&fx, v), picture, "whole frames for the picture");
        let sound = &fx.seq.track(s).unwrap().transitions;
        assert_eq!(sound[0].end(), sound[1].start, "the sound's two never play at once");
        assert_eq!(sound[0].end() - f(10 + rolled), f(20) - sound[1].start, "and share the clip evenly");
    }
}

#[test]
fn a_fade_on_the_picture_keeps_a_whole_frame() {
    for (left, want) in [(2, vec![(10, 11), (11, 12)]), (1, vec![(10, 11)])] {
        let mut fx = Fx::new();
        let v = fx.v(0);
        let clip = faded_clip(&mut fx, v, "crossDissolve");
        trim(&mut fx.seq, clip, Edge::Out, TrimMode::Regular, -f(20 - left), &mut Fx::ctx(&mut 1)).unwrap();
        assert_eq!(fade_ranges(&fx, v), want, "{left} frames left");
        for tr in &fx.seq.track(v).unwrap().transitions {
            assert_eq!(tr.start, R.snap(tr.start));
        }
    }
}

#[test]
fn a_roll_keeps_the_frames_of_a_slow_reversed_clip() {
    // At 1/11 speed the rounded length of 14 frames is not that of 13 and one more.
    let mut fx = Fx::new();
    let v = fx.v(0);
    let left = fx.put(v, 0, 13, 1);
    let right = fx.put(v, 13, 10, 20);
    let clip = fx.seq.find_item_mut(left).unwrap().1;
    (clip.speed, clip.reverse) = (1.0 / 11.0, true);
    let before = clip.clone();
    assert_eq!(roll(&mut fx.seq, left, right, f(1), &mut Fx::ctx(&mut fx.next)).unwrap(), f(1));
    let after = fx.seq.find_item(left).unwrap().1;
    for frame in 0..13 {
        assert_eq!(after.source_time_at(f(frame)), before.source_time_at(f(frame)), "frame {frame}");
    }
}

#[test]
fn the_clock_of_a_held_clip_stays_a_time_that_can_be_stored() {
    let hour = f(24 * 3600);
    let held = |reverse| {
        let mut fx = Fx::new();
        let v = fx.v(0);
        let id = fx.put(v, 24 * 3600, 24, 0);
        let clip = fx.seq.find_item_mut(id).unwrap().1;
        (clip.speed, clip.reverse, clip.frame_hold) = (10.0, reverse, Some(f(3)));
        (fx, v, id)
    };
    // An hour at ten times the speed is more than a time can count: the edge stops before that.
    let (mut fx, _, id) = held(false);
    let limit = clamp_trim(&fx.seq, id, Edge::In, TrimMode::Regular, -hour, &Fx::ctx(&mut 1)).unwrap();
    assert!(-hour < limit && limit < Tick::ZERO);
    assert_eq!(trim(&mut fx.seq, id, Edge::In, TrimMode::Regular, -hour, &mut Fx::ctx(&mut 1)).unwrap(), limit);
    let clip = fx.seq.find_item(id).unwrap().1.clone();
    assert!(clip.source_in >= Tick::MIN && clip.source_in < Tick::MIN + f(10));
    // It can go back all the way.
    trim(&mut fx.seq, id, Edge::In, TrimMode::Regular, -limit, &mut Fx::ctx(&mut 1)).unwrap();
    assert_eq!(fx.seq.find_item(id).unwrap().1.source_in, Tick::ZERO);
    // The Out of a reversed one, alone and with linked sound that could go on.
    let (mut fx, _, id) = held(true);
    let sound = fx.put(fx.a(0), 24 * 3600, 24, 0);
    let mut next = fx.next;
    let mut ctx = EditCtx { next_id: &mut next, media_duration: &|_| None, media_start: &|_| Tick::ZERO, min_duration: f(1) };
    let d = ripple_trim_group(&mut fx.seq, &[sound, id], Edge::Out, hour, &mut ctx).unwrap();
    assert!(d > Tick::ZERO && d < hour);
    assert!(fx.seq.find_item(id).unwrap().1.source_in >= Tick::MIN);
    // A held clip stops at its neighbour like any other.
    let (mut fx, v, id) = held(false);
    fx.put(v, 24 * 3600 - 4, 2, 0);
    assert_eq!(clamp_trim(&fx.seq, id, Edge::In, TrimMode::Regular, -f(9), &Fx::ctx(&mut 1)).unwrap(), -f(2));
}

#[test]
fn a_held_camera_plays_from_the_same_place_once_released() {
    for reverse in [false, true] {
        for hold in [None, Some(false), Some(true)] {
            let (_, _, mut piece) = flatten_camera(reverse, hold);
            piece.frame_hold = None;
            assert_eq!(piece.source_in, f(if reverse { 154 } else { 130 }), "reverse {reverse} hold {hold:?}");
        }
    }
}
