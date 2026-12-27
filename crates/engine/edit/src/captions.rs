//! Caption edits.
//!
//! Captions live on caption tracks ([`CaptionTrack`]); like track items they never overlap. Every
//! function validates first and returns an error leaving the sequence untouched, or applies the
//! whole edit. Locked caption tracks refuse edits. Sync-locked caption tracks follow insert and
//! extract edits on the media tracks (see [`crate::insert`] / [`crate::extract`]).

use std::collections::HashMap;

use kition_film_project::{Caption, CaptionTrack, ClipId, Sequence, TrackId};
use kition_media_time::{Tick, TimeRange};

use crate::{Edge, EditCtx, EditError, Result};

/// Default duration of a new caption (about three seconds).
pub const DEFAULT_SECONDS: i64 = 3;

fn track_mut(seq: &mut Sequence, id: TrackId) -> Result<&mut CaptionTrack> {
    let t = seq.caption_track_mut(id).ok_or(EditError::NoTrack(id))?;
    if t.locked {
        return Err(EditError::Locked);
    }
    Ok(t)
}

fn owner(seq: &Sequence, id: ClipId) -> Result<TrackId> {
    seq.find_caption(id).map(|(t, _)| t).ok_or(EditError::NoItem(id))
}

/// Previous end / next start around caption `id` on its track.
fn neighbours(t: &CaptionTrack, id: ClipId) -> (Tick, Tick) {
    let i = t.captions.iter().position(|c| c.id == id).unwrap_or(0);
    let prev = if i > 0 { t.captions[i - 1].end() } else { Tick::ZERO };
    let next = t.captions.get(i + 1).map(|c| c.start).unwrap_or(Tick::MAX);
    (prev, next)
}

/// Add a caption at `start`. The duration is cut short at the next caption; fails if a caption
/// already covers `start` or less than one frame would remain.
pub fn add_caption(seq: &mut Sequence, track: TrackId, start: Tick, duration: Tick, text: &str, ctx: &mut EditCtx) -> Result<ClipId> {
    let start = start.max(Tick::ZERO);
    let t = track_mut(seq, track)?;
    if t.caption_at(start).is_some() {
        return Err(EditError::Other("a caption already covers this time".into()));
    }
    let next = t.captions.iter().map(|c| c.start).filter(|s| *s > start).min().unwrap_or(Tick::MAX);
    let dur = duration.min(next - start);
    if dur < ctx.min_duration {
        return Err(EditError::TooShort);
    }
    let id = ClipId(ctx.alloc());
    t.captions.push(Caption { id, start, duration: dur, text: text.to_string(), speaker: None, cue_id: None, settings: String::new() });
    t.sort();
    Ok(id)
}

/// Split caption `id` at `t` (strictly inside it); both halves keep the text. Returns the new
/// (right) caption.
pub fn split_caption(seq: &mut Sequence, id: ClipId, t: Tick, ctx: &mut EditCtx) -> Result<ClipId> {
    let tid = owner(seq, id)?;
    let min = ctx.min_duration;
    let new_id = ClipId(ctx.alloc());
    let tr = track_mut(seq, tid)?;
    let c = tr.caption_mut(id).ok_or(EditError::NoItem(id))?;
    if t - c.start < min || c.end() - t < min {
        return Err(EditError::TooShort);
    }
    let mut right = c.clone();
    right.id = new_id;
    right.start = t;
    right.duration = c.end() - t;
    right.cue_id = None;
    c.duration = t - c.start;
    tr.captions.push(right);
    tr.sort();
    Ok(new_id)
}

/// Split every caption strictly containing `t` on unlocked caption tracks (all when `tracks` is
/// empty). Returns the new captions.
pub fn split_captions_at(seq: &mut Sequence, tracks: &[TrackId], t: Tick, ctx: &mut EditCtx) -> Vec<ClipId> {
    let ids: Vec<ClipId> = seq
        .caption_tracks
        .iter()
        .filter(|tr| !tr.locked && (tracks.is_empty() || tracks.contains(&tr.id)))
        .filter_map(|tr| tr.caption_at(t).filter(|c| c.start < t).map(|c| c.id))
        .collect();
    ids.into_iter().filter_map(|id| split_caption(seq, id, t, ctx).ok()).collect()
}

/// Merge captions on one track into the first: it spans from the first start to the last end and
/// joins the texts with line breaks. The captions must be consecutive (none in between).
pub fn merge_captions(seq: &mut Sequence, ids: &[ClipId]) -> Result<ClipId> {
    if ids.len() < 2 {
        return Err(EditError::Nothing);
    }
    let tid = owner(seq, ids[0])?;
    for id in ids {
        if owner(seq, *id)? != tid {
            return Err(EditError::Other("captions to merge must be on one track".into()));
        }
    }
    let tr = track_mut(seq, tid)?;
    let mut idx: Vec<usize> = ids.iter().filter_map(|id| tr.captions.iter().position(|c| c.id == *id)).collect();
    idx.sort_unstable();
    idx.dedup();
    if idx.windows(2).any(|w| w[1] != w[0] + 1) {
        return Err(EditError::Other("captions to merge must be next to each other".into()));
    }
    let (Some(&first), Some(&last)) = (idx.first(), idx.last()) else {
        return Err(EditError::Nothing);
    };
    let end = tr.captions[last].end();
    let text: Vec<String> = idx.iter().map(|&i| tr.captions[i].text.trim().to_string()).filter(|t| !t.is_empty()).collect();
    let keep = tr.captions[first].id;
    let c = &mut tr.captions[first];
    c.duration = end - c.start;
    c.text = text.join("\n");
    tr.captions.drain(first + 1..=last);
    Ok(keep)
}

/// Change a caption's text and/or speaker.
pub fn set_caption(seq: &mut Sequence, id: ClipId, text: Option<&str>, speaker: Option<Option<&str>>) -> Result<()> {
    let tid = owner(seq, id)?;
    let c = track_mut(seq, tid)?.caption_mut(id).ok_or(EditError::NoItem(id))?;
    if let Some(t) = text {
        c.text = t.replace("\r\n", "\n");
    }
    if let Some(s) = speaker {
        c.speaker = s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    }
    Ok(())
}

/// Set a caption's in and out points directly (Captions panel timecode fields).
pub fn set_caption_times(seq: &mut Sequence, id: ClipId, start: Tick, end: Tick, ctx: &EditCtx) -> Result<()> {
    let tid = owner(seq, id)?;
    let tr = track_mut(seq, tid)?;
    if end - start < ctx.min_duration || start < Tick::ZERO {
        return Err(EditError::TooShort);
    }
    if tr.captions.iter().any(|c| c.id != id && c.start < end && start < c.end()) {
        return Err(EditError::Other("captions would overlap".into()));
    }
    let c = tr.caption_mut(id).ok_or(EditError::NoItem(id))?;
    // Moving both edges by the same amount carries the word times with the caption.
    // A trim leaves the words at their original times in the sequence.
    if start != c.start && end - start == c.duration {
        c.shift(start - c.start);
    } else {
        c.start = start;
        c.duration = end - start;
    }
    tr.sort();
    Ok(())
}

/// Trim a caption edge by `delta`, limited by its neighbours and a one-frame minimum. Returns the
/// delta applied.
pub fn trim_caption(seq: &mut Sequence, id: ClipId, edge: Edge, delta: Tick, ctx: &EditCtx) -> Result<Tick> {
    let tid = owner(seq, id)?;
    let tr = track_mut(seq, tid)?;
    let (prev, next) = neighbours(tr, id);
    let c = tr.caption_mut(id).ok_or(EditError::NoItem(id))?;
    let d = match edge {
        Edge::In => delta.clamp(prev - c.start, c.duration - ctx.min_duration),
        Edge::Out => delta.clamp(ctx.min_duration - c.duration, next - c.end()),
    };
    if d == Tick::ZERO {
        return Err(EditError::Nothing);
    }
    match edge {
        Edge::In => {
            c.start += d;
            c.duration -= d;
        }
        Edge::Out => c.duration += d,
    }
    Ok(d)
}

/// Move captions by `delta`, clamped so they stay at or after zero and do not overlap captions
/// that are not moving. Returns the delta applied.
pub fn move_captions(seq: &mut Sequence, ids: &[ClipId], delta: Tick) -> Result<Tick> {
    let mut lo = Tick::MIN;
    let mut hi = Tick::MAX;
    let mut tracks = Vec::new();
    for id in ids {
        let tid = owner(seq, *id)?;
        let tr = seq.caption_track(tid).ok_or(EditError::NoTrack(tid))?;
        if tr.locked {
            return Err(EditError::Locked);
        }
        let c = tr.caption(*id).ok_or(EditError::NoItem(*id))?;
        lo = lo.max(-c.start);
        // nearest non-moving neighbours on each side
        for o in tr.captions.iter().filter(|o| !ids.contains(&o.id)) {
            if o.end() <= c.start {
                lo = lo.max(o.end() - c.start);
            } else if o.start >= c.end() {
                hi = hi.min(o.start - c.end());
            } else {
                return Err(EditError::Other("captions overlap".into()));
            }
        }
        if !tracks.contains(&tid) {
            tracks.push(tid);
        }
    }
    // a gap between moving and non-moving captions is jumped over only when it fits entirely
    let d = delta.clamp(lo.min(Tick::ZERO), hi.max(Tick::ZERO));
    if d == Tick::ZERO {
        return Err(EditError::Nothing);
    }
    for tid in tracks {
        let Some(tr) = seq.caption_track_mut(tid) else { continue };
        for c in tr.captions.iter_mut().filter(|c| ids.contains(&c.id)) {
            c.shift(d);
        }
        tr.sort();
    }
    Ok(d)
}

/// Delete captions. With `ripple`, later captions on the same track move left to close each gap.
pub fn delete_captions(seq: &mut Sequence, ids: &[ClipId], ripple: bool) -> Result<usize> {
    // Validate the entire selection in request order before editing any track.
    let mut selected: HashMap<_, _> = ids.iter().map(|&id| (id, None)).collect();
    for tr in &seq.caption_tracks {
        for c in &tr.captions {
            if let Some(locked) = selected.get_mut(&c.id) {
                *locked = Some(tr.locked);
            }
        }
    }
    for id in ids {
        if selected[id].ok_or(EditError::NoItem(*id))? {
            return Err(EditError::Locked);
        }
    }
    // Cues are sorted and never overlap. Shift each survivor once by the exact time
    // removed before it on its own track, even for a long list of disjoint cuts.
    for tr in seq.caption_tracks.iter_mut().filter(|t| !t.locked) {
        let mut delta = Tick::ZERO;
        tr.captions.retain_mut(|c| {
            if selected.contains_key(&c.id) {
                if ripple {
                    delta -= c.duration;
                }
                return false;
            }
            if delta != Tick::ZERO {
                c.shift(delta);
            }
            true
        });
    }
    Ok(selected.len())
}

/// Close the time of deleted captions beside clips that were ripple deleted with them. `deleted`: the
/// track and time of each caption, `closed`: the time the clips' delete closed, both where they were
/// before either (`closed` in time order). A track that follows the clips closes only what is left.
pub fn close_deleted(seq: &mut Sequence, deleted: &[(TrackId, TimeRange)], closed: &[TimeRange]) {
    for tr in &mut seq.caption_tracks {
        let closed: &[TimeRange] = if tr.locked || !tr.sync_lock { &[] } else { closed };
        let mut open: Vec<TimeRange> = deleted
            .iter()
            .filter(|(track, _)| *track == tr.id)
            .map(|(_, r)| TimeRange::from_bounds(closed_up(closed, r.start), closed_up(closed, r.end())))
            .filter(|r| !r.is_empty())
            .collect();
        open.sort_by_key(|r| r.start);
        close_cuts(tr, &open);
    }
}

/// Shift every caption starting at or after `at` by `delta`.
pub fn shift_from(tr: &mut CaptionTrack, at: Tick, delta: Tick) {
    for c in tr.captions.iter_mut().filter(|c| c.start >= at) {
        c.shift(delta);
    }
}

/// Open a gap of `dur` at `at` (insert edit): a caption straddling `at` is split.
pub fn insert_gap(tr: &mut CaptionTrack, at: Tick, dur: Tick, ctx: &mut EditCtx) {
    if let Some(c) = tr.caption_at(at).filter(|c| c.start < at).cloned() {
        let mut right = c.clone();
        right.id = ClipId(ctx.alloc());
        right.start = at;
        right.duration = c.end() - at;
        right.cue_id = None;
        if let Some(l) = tr.caption_mut(c.id) {
            l.duration = at - c.start;
        }
        tr.captions.push(right);
        tr.sort();
    }
    shift_from(tr, at, dur);
}

/// Close `cuts` (in time order, apart from each other) on a caption track. Each caption moves once,
/// by all the time that closes before it, so its words are rounded once however many cuts there are.
/// False, with nothing changed, when a caption is in the way of one.
pub fn close_cuts(tr: &mut CaptionTrack, cuts: &[TimeRange]) -> bool {
    if tr.captions.iter().any(|c| cuts.iter().any(|cut| cut.overlaps(&c.range()))) {
        return false;
    }
    for c in &mut tr.captions {
        let closed = c.start - closed_up(cuts, c.start);
        if closed > Tick::ZERO {
            c.shift(-closed);
        }
    }
    true
}

/// Where `t` is once `cuts` have closed; a time inside a cut is at its join.
fn closed_up(cuts: &[TimeRange], t: Tick) -> Tick {
    cuts.iter().filter(|cut| cut.start < t).fold(t, |at, cut| at - cut.duration.min(t - cut.start))
}

/// Remove `range` from a caption track (captions inside go, captions across it are cut) and close
/// the gap (extract).
pub fn extract_range(tr: &mut CaptionTrack, range: TimeRange) {
    extract_ranges(tr, &[range]);
}

/// [`extract_range`] of `cuts` (in time order, apart from each other) in one step: a caption that
/// loses material in several places has its words moved, and rounded, once.
pub fn extract_ranges(tr: &mut CaptionTrack, cuts: &[TimeRange]) {
    tr.captions.retain_mut(|c| {
        let (s, e) = (c.start, c.end());
        let (start, end) = (closed_up(cuts, s), closed_up(cuts, e));
        if !cuts.iter().any(|cut| cut.overlaps(&c.range())) {
            if start != s {
                c.shift(start - s);
            }
            return true;
        }
        if end <= start {
            return false;
        }
        if c.text.contains('<') {
            c.text = words_after_cuts(&c.text, s, e, cuts);
        }
        c.start = start;
        c.duration = end - start;
        true
    });
    tr.sort();
}

/// Caption text whose words follow what stays of the caption `[s, e)` once `cuts` have closed. Times
/// inside a cut meet at its join: the words and styling stay, with one highlight at that
/// millisecond. A cut that takes the caption's own end has no words after it to move.
fn words_after_cuts(text: &str, s: Tick, e: Tick, cuts: &[TimeRange]) -> String {
    use kition_film_project::caption::{format_timestamp, map_timestamps};
    let ms = |t: Tick| t.to_units_floor(1000);
    let inside: Vec<TimeRange> = cuts.iter().copied().filter(|cut| cut.end() < e).collect();
    let tail = cuts.iter().find(|cut| cut.end() >= e && cut.start < e).map_or(e, |cut| cut.start);
    let mut joined = Vec::new();
    map_timestamps(text, |time| {
        let at = match inside.iter().find(|cut| cut.start <= time && time < cut.end()) {
            Some(cut) => ms(closed_up(&inside, cut.start)),
            None => {
                // Words move with the moment nearest them that is not rounded: the end of the
                // caption, the end of the cut before them, or the caption's start. The end is the
                // same moment for every cut before it, so cutting twice loses nothing either.
                let before = inside.iter().rfind(|cut| cut.end() <= time).filter(|cut| cut.end() > s);
                let from = match before {
                    Some(_) if tail == e && !inside.iter().any(|cut| cut.start > time) => e,
                    Some(cut) => cut.end(),
                    None => s,
                };
                let at = ms(time) + ms(closed_up(&inside, from)) - ms(from);
                before.map_or(at, |cut| at.max(ms(closed_up(&inside, cut.start))))
            }
        };
        if inside.iter().any(|cut| ms(closed_up(&inside, cut.start)) == at) {
            if joined.contains(&at) {
                return None;
            }
            joined.push(at);
        }
        Some(format_timestamp(Tick::from_units(at, 1000)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kition_film_project::CaptionFormat;

    fn seq_with(captions: &[(i64, i64, &str)]) -> (Sequence, TrackId) {
        let mut p = kition_film_project::Project::new("t");
        let sid = p.new_sequence("s", Default::default(), 1, 1, None);
        let mut seq = p.sequence(sid).unwrap().clone();
        let tid = TrackId(900);
        let mut tr = CaptionTrack::new(tid, "Subtitle".into(), CaptionFormat::Subtitle);
        for (i, (s, d, t)) in captions.iter().enumerate() {
            tr.captions.push(Caption {
                id: ClipId(1000 + i as u64),
                start: Tick(*s),
                duration: Tick(*d),
                text: t.to_string(),
                speaker: None,
                cue_id: None,
                settings: String::new(),
            });
        }
        seq.caption_tracks.push(tr);
        (seq, tid)
    }

    fn ctx(next: &mut u64) -> EditCtx<'_> {
        static NONE: fn(kition_film_project::ItemId) -> Option<Tick> = |_| None;
        EditCtx { next_id: next, media_duration: &NONE, media_start: &|_| Tick::ZERO, min_duration: Tick(10) }
    }

    fn spans(seq: &Sequence, tid: TrackId) -> Vec<(i64, i64, String)> {
        seq.caption_track(tid).unwrap().captions.iter().map(|c| (c.start.0, c.end().0, c.text.clone())).collect()
    }

    #[test]
    fn add_clamps_to_next() {
        let (mut seq, tid) = seq_with(&[(100, 50, "b")]);
        let mut n = 1;
        let id = add_caption(&mut seq, tid, Tick(40), Tick(1000), "a", &mut ctx(&mut n)).unwrap();
        assert_eq!(seq.find_caption(id).unwrap().1.end(), Tick(100));
        assert!(add_caption(&mut seq, tid, Tick(120), Tick(10), "x", &mut ctx(&mut n)).is_err());
        assert!(add_caption(&mut seq, tid, Tick(95), Tick(10), "x", &mut ctx(&mut n)).is_err(), "would be shorter than min");
        assert!(seq.check().is_ok());
    }

    #[test]
    fn split_and_merge() {
        let (mut seq, tid) = seq_with(&[(0, 100, "hello"), (100, 50, "world")]);
        let mut n = 1;
        let r = split_caption(&mut seq, ClipId(1000), Tick(40), &mut ctx(&mut n)).unwrap();
        assert_eq!(spans(&seq, tid), vec![(0, 40, "hello".into()), (40, 100, "hello".into()), (100, 150, "world".into())]);
        assert!(split_caption(&mut seq, r, Tick(45), &mut ctx(&mut n)).is_err());
        let m = merge_captions(&mut seq, &[r, ClipId(1001)]).unwrap();
        assert_eq!(m, r);
        assert_eq!(spans(&seq, tid), vec![(0, 40, "hello".into()), (40, 150, "hello\nworld".into())]);
        // not adjacent
        let (mut seq, _) = seq_with(&[(0, 10, "a"), (20, 10, "b"), (40, 10, "c")]);
        assert!(merge_captions(&mut seq, &[ClipId(1000), ClipId(1002)]).is_err());
    }

    #[test]
    fn set_times_moves_word_timestamps_only_when_moving_the_whole_caption() {
        let ms = |n| Tick::from_units(n, 1000);
        let words = "<00:00:01.000><i>one</i> <00:00:01.400>two<00:00:01.800>";
        let (mut seq, _) = seq_with(&[(ms(1000).0, ms(800).0, words)]);
        let id = ClipId(1000);
        let mut next = 1;
        let ctx = ctx(&mut next);

        set_caption_times(&mut seq, id, ms(3000), ms(3800), &ctx).unwrap();
        let moved = "<00:00:03.000><i>one</i> <00:00:03.400>two<00:00:03.800>";
        assert_eq!(seq.find_caption(id).unwrap().1.text, moved, "moving both caption edges must shift the word timestamps");
        set_caption_times(&mut seq, id, ms(1000), ms(1800), &ctx).unwrap();
        assert_eq!(seq.find_caption(id).unwrap().1.text, words);

        set_caption_times(&mut seq, id, ms(1080), ms(1800), &ctx).unwrap();
        assert_eq!(seq.find_caption(id).unwrap().1.text, words, "trimming the In point must keep word times fixed");
        set_caption_times(&mut seq, id, ms(1080), ms(1720), &ctx).unwrap();
        assert_eq!(seq.find_caption(id).unwrap().1.text, words, "trimming the Out point must keep word times fixed");
    }

    #[test]
    fn extract_caption_words_on_both_sides_of_a_gap() {
        let ms = |n| Tick::from_units(n, 1000);
        let words = "<00:00:01.500><i>one</i> <00:00:04.500>two";
        let (mut seq, tid) = seq_with(&[(ms(1000).0, ms(4000).0, words)]);
        let tr = seq.caption_track_mut(tid).unwrap();
        extract_range(tr, TimeRange::new(ms(2000), ms(1000)));
        let cue = &tr.captions[0];
        assert_eq!((cue.start, cue.end()), (ms(1000), ms(4000)));
        assert_eq!(cue.text, "<00:00:01.500><i>one</i> <00:00:03.500>two", "the second word is past the shortened cue");
    }

    #[test]
    fn extract_caption_words_when_the_cue_starts_inside_the_cut() {
        let ms = |n| Tick::from_units(n, 1000);
        let words = "<00:00:02.500><b>one</b> <00:00:03.000>two <00:00:03.750>three";
        let (mut seq, tid) = seq_with(&[(ms(2500).0, ms(2000).0, words)]);
        let tr = seq.caption_track_mut(tid).unwrap();
        extract_range(tr, TimeRange::new(ms(2000), ms(1000)));
        let cue = &tr.captions[0];
        assert_eq!((cue.start, cue.end()), (ms(2000), ms(3500)));
        assert_eq!(cue.text, "<00:00:02.000><b>one</b> two <00:00:02.750>three", "the highlights did not follow the surviving audio");
    }

    #[test]
    fn trim_and_move_clamp() {
        let (mut seq, tid) = seq_with(&[(0, 100, "a"), (150, 50, "b"), (300, 50, "c")]);
        let n = &mut 1;
        assert_eq!(trim_caption(&mut seq, ClipId(1001), Edge::In, Tick(-500), &ctx(n)).unwrap(), Tick(-50));
        assert_eq!(trim_caption(&mut seq, ClipId(1001), Edge::Out, Tick(500), &ctx(n)).unwrap(), Tick(100));
        assert_eq!(spans(&seq, tid)[1], (100, 300, "b".into()));
        assert_eq!(trim_caption(&mut seq, ClipId(1001), Edge::Out, Tick(-1000), &ctx(n)).unwrap(), Tick(-190));
        // move c left: stops at b's end (110)
        assert_eq!(move_captions(&mut seq, &[ClipId(1002)], Tick(-1000)).unwrap(), Tick(-190));
        assert_eq!(spans(&seq, tid)[2], (110, 160, "c".into()));
        // a cannot move right (b is flush against it); b and c move together freely
        assert_eq!(move_captions(&mut seq, &[ClipId(1000)], Tick(5)), Err(EditError::Nothing));
        assert_eq!(move_captions(&mut seq, &[ClipId(1001), ClipId(1002)], Tick(5)).unwrap(), Tick(5));
        assert_eq!(spans(&seq, tid)[1..], [(105, 115, "b".into()), (115, 165, "c".into())]);
        assert!(seq.check().is_ok());
    }

    #[test]
    fn caption_ripple_words_match_one_move_and_round_trip_from_a_fractional_start() {
        let frame = |n| Tick::from_units(n, 30);
        let words = "<00:00:00.066><b>first</b> <00:00:00.266>next<00:00:00.566>";
        let (mut seq, tid) = seq_with(&[(frame(2).0, frame(30).0, words)]);
        let id = ClipId(1000);
        let mut once = seq.clone();
        move_captions(&mut once, &[id], frame(3)).unwrap();
        assert_eq!(once.find_caption(id).unwrap().1.text, "<00:00:00.166><b>first</b> <00:00:00.366>next<00:00:00.666>");
        for _ in 0..3 {
            move_captions(&mut seq, &[id], frame(1)).unwrap();
        }
        assert_eq!(spans(&seq, tid), spans(&once, tid), "three one-frame moves must match a three-frame move");
        let mut next = 1;
        for start in [4, 3, 2] {
            set_caption_times(&mut seq, id, frame(start), frame(start + 30), &ctx(&mut next)).unwrap();
        }
        assert_eq!(seq.find_caption(id).unwrap().1.text, words);
    }

    #[test]
    fn caption_ripple_words_survive_inserting_and_extracting_one_frame() {
        let frame = Tick::from_units(1, 30);
        let words = "<00:00:00.066><u>sing</u>";
        let (mut seq, tid) = seq_with(&[(Tick::from_units(2, 30).0, Tick::from_units(1, 1).0, words)]);
        let track = seq.caption_track_mut(tid).unwrap();
        let before = track.clone();
        let mut next = 1;
        insert_gap(track, Tick::ZERO, frame, &mut ctx(&mut next));
        assert_eq!(track.captions[0].text, "<00:00:00.100><u>sing</u>", "the first word must follow the cue into its new millisecond");
        extract_range(track, TimeRange::new(Tick::ZERO, frame));
        assert_eq!(*track, before);
    }

    #[test]
    fn caption_ripple_words_sum_only_the_cuts_before_each_cue() {
        let frame = |n| Tick::from_units(n, 30).0;
        let words = "<00:00:01.500><i>one</i> <00:00:01.800><b>two</b>";
        let (mut seq, tid) = seq_with(&[
            (0, frame(1), "cut"),
            (frame(2), frame(1), "cut"),
            (frame(3), frame(5), "<00:00:00.150>middle"),
            (frame(9), frame(1), "cut"),
            (frame(30), frame(30), words),
        ]);
        let cuts = [ClipId(1003), ClipId(1000), ClipId(1001), ClipId(1000)];
        assert_eq!(delete_captions(&mut seq, &cuts, true).unwrap(), 3);
        let cues = &seq.caption_track(tid).unwrap().captions;
        assert_eq!((cues[0].start.0, cues[0].duration.0), (frame(1), frame(5)));
        assert_eq!((cues[1].start.0, cues[1].duration.0), (frame(27), frame(30)));
        assert_eq!(cues[1].text, "<00:00:01.400><i>one</i> <00:00:01.700><b>two</b>", "the three cuts remove exactly 100 ms");
        assert_eq!(cues[0].text, "<00:00:00.083>middle");
        assert!(seq.check().is_ok());
    }

    #[test]
    fn caption_ripple_words_stay_in_sync_after_many_short_cuts() {
        let frame = |n| Tick::from_units(n, 30).0;
        let mut rows: Vec<_> = (0..150).map(|i| (frame(i), frame(1), "cut")).collect();
        rows.push((frame(180), frame(30), "<00:00:06.500>sing"));
        let (mut seq, tid) = seq_with(&rows);
        let cuts: Vec<_> = (1000..1150).map(ClipId).collect();
        assert_eq!(delete_captions(&mut seq, &cuts, true).unwrap(), 150);
        let cue = &seq.caption_track(tid).unwrap().captions[0];
        assert_eq!(cue.start.0, frame(30));
        assert_eq!(cue.text, "<00:00:01.500>sing", "the highlight must stay half a second into the cue");
    }

    #[test]
    fn caption_ripple_words_respect_locks_and_plain_deletes() {
        let words = "<00:00:01.500>sing";
        let second = Tick::from_units(1, 1).0;
        let (mut seq, tid) = seq_with(&[(0, second, "cut"), (second, second, words)]);
        let mut other = seq.caption_track(tid).unwrap().clone();
        other.id = TrackId(901);
        other.locked = true;
        other.captions[0].id = ClipId(2000);
        other.captions[1].id = ClipId(2001);
        seq.caption_tracks.push(other);
        let before = seq.caption_tracks.clone();
        assert_eq!(delete_captions(&mut seq, &[ClipId(1000), ClipId(2000)], true), Err(EditError::Locked));
        assert_eq!(delete_captions(&mut seq, &[ClipId(1000), ClipId(3000)], true), Err(EditError::NoItem(ClipId(3000))));
        assert_eq!(seq.caption_tracks, before);
        assert_eq!(delete_captions(&mut seq, &[ClipId(1000)], false).unwrap(), 1);
        assert_eq!(seq.caption_tracks[0].captions[0], before[0].captions[1]);
        assert_eq!(seq.caption_tracks[1], before[1]);
    }

    #[test]
    fn words_lose_no_time_to_several_cuts_inside_one_caption() {
        let frame = |n| Tick::from_units(n, 30);
        let cut = |n| TimeRange::new(frame(n), frame(1));
        let words = "<00:00:00.500>one <00:00:01.500>two<00:00:02.000>";
        let after = "<00:00:00.400>one <00:00:01.400>two<00:00:01.900>";
        let (mut seq, tid) = seq_with(&[(0, frame(60).0, words)]);
        let mut apart = seq.clone();
        extract_ranges(seq.caption_track_mut(tid).unwrap(), &[cut(3), cut(6), cut(9)]);
        assert_eq!(spans(&seq, tid), vec![(0, frame(57).0, after.into())], "three frames are exactly 100 ms");
        // one at a time, as three edits
        for at in [9, 6, 3] {
            extract_range(apart.caption_track_mut(tid).unwrap(), cut(at));
        }
        assert_eq!(spans(&apart, tid), spans(&seq, tid));
        // a word between two cuts follows the first of them only
        let (mut seq, tid) = seq_with(&[(0, frame(60).0, "<00:00:00.700>one <00:00:01.500>two")]);
        extract_ranges(seq.caption_track_mut(tid).unwrap(), &[cut(3), cut(30)]);
        assert_eq!(seq.caption_track(tid).unwrap().captions[0].text, "<00:00:00.667>one <00:00:01.433>two");
    }

    #[test]
    fn a_word_on_the_end_of_a_caption_stays_on_it() {
        let frame = |n| Tick::from_units(n, 30);
        let (mut seq, tid) = seq_with(&[(frame(2).0, frame(31).0, "<00:00:00.066>sing<00:00:01.100>")]);
        let before = seq.clone();
        move_captions(&mut seq, &[ClipId(1000)], frame(1)).unwrap();
        // the caption ends at 1133.3 ms: a word at 1134 would be past it
        assert_eq!(spans(&seq, tid), vec![(frame(3).0, frame(34).0, "<00:00:00.100>sing<00:00:01.133>".into())]);
        move_captions(&mut seq, &[ClipId(1000)], -frame(1)).unwrap();
        assert_eq!(seq, before);
    }

    #[test]
    fn captions_deleted_beside_clips_close_only_what_the_clips_did_not() {
        // captions at 0..100 and 100..150 go; the clips' delete closed 0..100 and moved the last one
        for (sync, start) in [(true, 150), (false, 100)] {
            let (mut seq, tid) = seq_with(&[(if sync { 200 } else { 250 }, 50, "last")]);
            seq.caption_track_mut(tid).unwrap().sync_lock = sync;
            let gone = [(tid, TimeRange::new(Tick(100), Tick(50))), (tid, TimeRange::new(Tick::ZERO, Tick(100)))];
            close_deleted(&mut seq, &gone, &[TimeRange::new(Tick::ZERO, Tick(100))]);
            assert_eq!(spans(&seq, tid), vec![(start, start + 50, "last".into())], "sync lock {sync}");
        }
    }

    #[test]
    fn delete_ripple_and_sync() {
        let (mut seq, tid) = seq_with(&[(0, 100, "a"), (100, 50, "b"), (200, 50, "c")]);
        delete_captions(&mut seq, &[ClipId(1001)], true).unwrap();
        assert_eq!(spans(&seq, tid), vec![(0, 100, "a".into()), (150, 200, "c".into())]);
        let mut n = 1;
        let tr = seq.caption_track_mut(tid).unwrap();
        insert_gap(tr, Tick(50), Tick(30), &mut ctx(&mut n));
        assert_eq!(spans(&seq, tid), vec![(0, 50, "a".into()), (80, 130, "a".into()), (180, 230, "c".into())]);
        let tr = seq.caption_track_mut(tid).unwrap();
        extract_range(tr, TimeRange::new(Tick(40), Tick(150)));
        assert_eq!(spans(&seq, tid), vec![(0, 40, "a".into()), (40, 80, "c".into())]);
    }

    #[test]
    fn locked_refuses() {
        let (mut seq, tid) = seq_with(&[(0, 100, "a")]);
        seq.caption_track_mut(tid).unwrap().locked = true;
        assert_eq!(set_caption(&mut seq, ClipId(1000), Some("x"), None), Err(EditError::Locked));
        assert_eq!(delete_captions(&mut seq, &[ClipId(1000)], false), Err(EditError::Locked));
    }
}
